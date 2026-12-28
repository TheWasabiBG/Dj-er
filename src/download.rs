//! The queue: looks links up, then one background thread downloads the chosen videos in turn.

use crate::saved::{self, Entry};
use crate::{analyse, tools};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

const PROGRESS: &str = "download:PROG\t%(progress._percent_str)s";
const FINISHED: &str = "after_move:FILE\t%(filepath)s";
const LOOKUP: &str =
    "%(id)s\t%(webpage_url)s\t%(extractor_key)s\t%(duration_string|)s\t%(playlist_title|)s\t%(title)s";

#[derive(Clone, Default, Debug, PartialEq)]
pub enum Status {
    /// Listed, and waiting for the user to click Download.
    #[default]
    Ready,
    Queued,
    Running(f32),
    Done,
    Failed(String),
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum Format {
    #[default]
    Mp4,
    Mp3,
    Wav,
    Flac,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mp3 => "MP3",
            Self::Wav => "WAV",
            Self::Flac => "FLAC",
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Options {
    pub format: Format,
    /// The most lines an MP4 may have, or 0 for no limit.
    pub height: u32,
    /// Puts the thumbnail in an MP3 or FLAC as its cover.
    pub cover: bool,
    pub open_when_done: bool,
    /// Finds the tempo and key.
    pub analyse: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Video {
    pub id: u64,
    pub url: String,
    pub thumbnail: String,
    pub title: String,
    pub duration: String,
    pub selected: bool,
    pub status: Status,
    /// Set when the user clicks Download.
    pub options: Options,
    pub folder: PathBuf,
    /// "128 BPM" and "8A Am", once known.
    pub tempo: String,
    pub key: String,
    /// Says when and how it was downloaded before, if that file is still there.
    pub saved: String,
}

impl Video {
    pub fn can_select(&self) -> bool {
        matches!(self.status, Status::Ready | Status::Failed(_))
    }
}

/// Everything that came from one link: a single video or a playlist.
#[derive(Default)]
pub struct Group {
    pub id: u64,
    pub link: String,
    /// Empty for a single video.
    pub title: String,
    pub loading: bool,
    /// These are search results, and the link is what was searched for.
    pub search: bool,
    pub error: Option<String>,
    pub videos: Vec<Video>,
}

/// None when the tools are ready, otherwise the current step or the error.
pub type Setup = Option<Result<&'static str, String>>;

#[derive(Default)]
pub struct State {
    pub groups: Vec<Group>,
    pub setup: Setup,
    next_id: u64,
    /// How many threads are downloading.
    workers: usize,
    /// The folder to show when the last one is done.
    open: Option<PathBuf>,
    /// Finished downloads, oldest first.
    pub history: Vec<Entry>,
    /// The video being listened to, and whether its sound has started.
    pub listening: Option<(u64, bool)>,
    closing: bool,
    /// Running programs as (video or group id, process id). Id 0 is the setup.
    processes: Vec<(u64, u32)>,
}

impl State {
    fn videos(&mut self) -> impl Iterator<Item = &mut Video> {
        self.groups.iter_mut().flat_map(|group| &mut group.videos)
    }

    pub fn video(&mut self, id: u64) -> Option<&mut Video> {
        self.videos().find(|video| video.id == id)
    }

    fn group(&mut self, id: u64) -> Option<&mut Group> {
        self.groups.iter_mut().find(|group| group.id == id)
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// What the history says about a video that was downloaded before.
    fn saved_before(&self, url: &str) -> String {
        let entry = self.history.iter().rev().find(|entry| entry.url == url && entry.file.exists());
        entry.map(|entry| format!("Already saved as {} on {}", entry.format, entry.day())).unwrap_or_default()
    }

    /// How many videos a click on Download would queue.
    pub fn selected(&self) -> usize {
        self.groups.iter().flat_map(|group| &group.videos).filter(|video| video.selected && video.can_select()).count()
    }
}

#[derive(Clone)]
pub struct Queue {
    state: Arc<Mutex<State>>,
    /// Called when something changed that has to be shown.
    changed: Arc<dyn Fn() + Send + Sync>,
    /// Off in tests, which must not write to the user's history.
    keep_history: bool,
}

/// The owner of the programs that play a video.
const LISTENING: u64 = u64::MAX;

impl Queue {
    pub fn new(changed: impl Fn() + Send + Sync + 'static, keep_history: bool) -> Self {
        let history = if keep_history { saved::load_history() } else { Vec::new() };
        Self { state: Arc::new(Mutex::new(State { history, ..Default::default() })), changed: Arc::new(changed), keep_history }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn set_setup(&self, setup: Setup) {
        self.lock().setup = setup;
        (self.changed)();
    }

    pub fn prepare_tools(&self) {
        let queue = self.clone();
        thread::spawn(move || tools::prepare(&queue));
    }

    /// Adds every link in the text and returns the rest. Text without any link is searched for.
    pub fn add(&self, text: &str) -> String {
        let (good, bad): (Vec<&str>, Vec<&str>) = text.split_whitespace().partition(|word| as_link(word).is_some());
        if good.is_empty() && !bad.is_empty() {
            self.search(&bad.join(" "));
            return String::new();
        }
        good.iter().filter_map(|word| as_link(word)).for_each(|link| self.add_link(&link));
        bad.join(" ")
    }

    /// Lists the videos behind a link, all selected, without downloading them.
    pub fn add_link(&self, link: &str) {
        self.look_up(link, false);
    }

    /// Lists the first videos YouTube finds, none selected.
    pub fn search(&self, words: &str) {
        self.look_up(words, true);
    }

    fn look_up(&self, link: &str, search: bool) {
        let link = link.to_owned();
        let mut state = self.lock();
        let id = state.new_id();
        state.groups.push(Group { id, link: link.clone(), loading: true, search, ..Default::default() });
        drop(state);

        let queue = self.clone();
        thread::spawn(move || {
            let mut command = tools::yt_dlp();
            command.args(["--flat-playlist", "--print", LOOKUP]);
            command.arg(if is_mix(&link) { "--no-playlist" } else { "--yes-playlist" });
            let target = if search { format!("ytsearch10:{link}") } else { link.clone() };
            command.args(["--", &target]);
            let result = tools::prepare(&queue).and_then(|()| {
                queue.run(id, &mut command, |line| {
                    if let Some((playlist, video)) = parse_lookup(line) {
                        let mut state = queue.lock();
                        let saved = state.saved_before(&video.url);
                        let video = Video { id: state.new_id(), selected: !search, saved, ..video };
                        if let Some(group) = state.group(id) {
                            group.title = if search { format!("Results for \u{201c}{link}\u{201d}") } else { playlist };
                            group.videos.push(video);
                        }
                    }
                })
            });
            if let Some(group) = queue.lock().group(id) {
                group.loading = false;
                if group.videos.is_empty() {
                    group.error = Some(result.err().unwrap_or_else(|| if search { "No videos found. Try other words." } else { "No videos found at this link" }.into()));
                }
            }
            (queue.changed)();
        });
    }

    pub fn select(&self, id: u64, selected: bool) {
        if let Some(video) = self.lock().video(id) {
            video.selected = selected;
        }
    }

    pub fn select_group(&self, id: u64, selected: bool) {
        if let Some(group) = self.lock().group(id) {
            for video in group.videos.iter_mut().filter(|video| video.can_select()) {
                video.selected = selected;
            }
        }
    }

    /// Removes a video or a whole group, and stops whatever is running for it.
    pub fn remove(&self, id: u64) {
        let mut state = self.lock();
        let mut ids = vec![id];
        if let Some(group) = state.group(id) {
            ids.extend(group.videos.iter().map(|video| video.id));
        }
        if state.listening.is_some_and(|(id, _)| ids.contains(&id)) {
            state.listening = None;
            ids.push(LISTENING);
        }
        state.processes.iter().filter(|(owner, _)| ids.contains(owner)).for_each(|(_, pid)| kill_tree(*pid));
        for group in &mut state.groups {
            group.videos.retain(|video| video.id != id);
        }
        state.groups.retain(|group| group.id != id && (group.loading || group.error.is_some() || !group.videos.is_empty()));
    }

    /// Stops everything when the window closes.
    pub fn close(&self) {
        let mut state = self.lock();
        state.closing = true;
        state.processes.iter().for_each(|(_, pid)| kill_tree(*pid));
    }

    /// Queues the selected videos with these options and this folder. Up to `at_once` of them run together.
    pub fn start(&self, options: Options, folder: &Path, at_once: usize) {
        let mut state = self.lock();
        for video in state.videos().filter(|video| video.selected && video.can_select()) {
            video.options = options;
            video.folder = folder.to_owned();
            video.status = Status::Queued;
        }
        let waiting = state.videos().filter(|video| video.status == Status::Queued).count();
        let new = waiting.min(at_once.saturating_sub(state.workers));
        state.workers += new;
        drop(state);
        (0..new).for_each(|_| self.work());
    }

    fn work(&self) {
        let queue = self.clone();
        thread::spawn(move || {
            while let Some(video) = queue.next() {
                (queue.changed)();
                let result = queue.download(&video);
                let mut state = queue.lock();
                if result.is_ok() && video.options.open_when_done {
                    state.open = Some(video.folder.clone());
                }
                if let Ok(entry) = &result {
                    state.history.push(entry.clone());
                    if queue.keep_history {
                        saved::add_to_history(entry);
                    }
                }
                if let Some(video) = state.video(video.id) {
                    video.selected = false;
                    video.status = match result {
                        Ok(entry) => {
                            (video.tempo, video.key) = (entry.tempo, entry.key);
                            Status::Done
                        }
                        Err(error) => Status::Failed(error),
                    };
                }
            }
            (queue.changed)();
            let mut state = queue.lock();
            let open = if state.workers == 0 && !state.closing { state.open.take() } else { None };
            drop(state);
            if let Some(folder) = open {
                tools::open_folder(&folder);
            }
        });
    }

    fn next(&self) -> Option<Video> {
        let mut state = self.lock();
        let closing = state.closing;
        let next = state.videos().find(|video| !closing && video.status == Status::Queued);
        if let Some(video) = next {
            video.status = Status::Running(0.0);
            return Some(video.clone());
        }
        state.workers -= 1;
        None
    }

    fn download(&self, video: &Video) -> Result<Entry, String> {
        let mut home = std::ffi::OsString::from("home:");
        home.push(&video.folder);
        let mut command = tools::yt_dlp();
        // The name is cut, because most disks allow no more than 255 bytes.
        command
            .args(["--newline", "--no-playlist", "--progress", "--progress-template", PROGRESS, "--print", FINISHED])
            .args(["-o", "%(title).180B [%(id)s].%(ext)s", "-P"])
            .arg(home)
            .args(format_args(video.options))
            .args(["--", &video.url]);
        let mut file = PathBuf::new();
        self.run(video.id, &mut command, |line| {
            if let Some(path) = line.strip_prefix("FILE\t") {
                file = path.into();
            }
            if let Some(percent) = parse_progress(line) {
                if let Some(video) = self.lock().video(video.id) {
                    video.status = Status::Running(percent);
                }
                (self.changed)();
            }
        })?;
        let (tempo, key) = if video.options.analyse { self.analyse(video.id, &file) } else { Default::default() };
        Ok(Entry {
            date: saved::today(),
            url: video.url.clone(),
            title: video.title.clone(),
            format: video.options.format.name().into(),
            file,
            tempo,
            key,
        })
    }

    /// The tempo and key of the first minutes of a file. Empty when they can't be found.
    fn analyse(&self, owner: u64, file: &Path) -> (String, String) {
        let mut command = tools::ffmpeg();
        command.arg("-i").arg(file).args(["-t", "240", "-vn", "-ac", "1", "-ar", &analyse::RATE.to_string(), "-f", "f32le", "pipe:1"]);
        let mut bytes = Vec::new();
        let read = self.run_with(owner, &mut command, |mut pipe| {
            let _ = pipe.read_to_end(&mut bytes);
        });
        if read.is_err() {
            return Default::default();
        }
        let sound: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let tempo = analyse::tempo(&sound).map(|bpm| format!("{bpm} BPM"));
        (tempo.unwrap_or_default(), analyse::key(&sound).unwrap_or_default())
    }

    /// Plays a video's sound, or stops it if it is playing. Only one plays at a time.
    #[cfg(windows)]
    pub fn listen(&self, id: u64) {
        let mut state = self.lock();
        let before = state.listening.take();
        state.processes.iter().filter(|(owner, _)| *owner == LISTENING).for_each(|(_, pid)| kill_tree(*pid));
        let Some(url) = state.video(id).map(|video| video.url.clone()) else { return };
        if before.is_some_and(|(before, _)| before == id) {
            return;
        }
        state.listening = Some((id, false));
        drop(state);
        let queue = self.clone();
        thread::spawn(move || {
            let _ = queue.play(id, &url);
            let mut state = queue.lock();
            if state.listening.is_some_and(|(now, _)| now == id) {
                state.listening = None;
            }
            drop(state);
            (queue.changed)();
        });
    }

    /// yt-dlp fetches the sound, ffmpeg unpacks it, and Windows plays it, all while it is still coming in.
    #[cfg(windows)]
    fn play(&self, id: u64, url: &str) -> std::io::Result<()> {
        let mut fetch = quiet(&mut tools::yt_dlp())
            .args(["--quiet", "--no-playlist", "-f", "ba[ext=webm]/ba/b", "-o", "-", "--", url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let unpack = quiet(&mut tools::ffmpeg())
            .args(["-i", "pipe:0", "-vn", "-ac", "2", "-ar", &crate::audio::RATE.to_string(), "-f", "s16le", "pipe:1"])
            .stdin(fetch.stdout.take().unwrap())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut unpack = unpack.inspect_err(|_| kill_tree(fetch.id()))?;
        let pids = [fetch.id(), unpack.id()];
        let wanted = |state: &State| !state.closing && state.listening.is_some_and(|(now, _)| now == id);
        {
            let mut state = self.lock();
            state.processes.extend(pids.map(|pid| (LISTENING, pid)));
            if !wanted(&state) {
                pids.into_iter().for_each(kill_tree);
            }
        }
        let mut sound = BufReader::new(unpack.stdout.take().unwrap());
        let mut bytes = Vec::new();
        crate::audio::play(|block| {
            bytes.resize(block.len() * 2, 0);
            if sound.read_exact(&mut bytes).is_err() {
                return false;
            }
            for (sample, bytes) in block.iter_mut().zip(bytes.chunks_exact(2)) {
                *sample = i16::from_le_bytes([bytes[0], bytes[1]]);
            }
            let mut state = self.lock();
            if !wanted(&state) {
                return false;
            }
            if state.listening == Some((id, false)) {
                state.listening = Some((id, true));
                (self.changed)();
            }
            true
        });
        pids.into_iter().for_each(kill_tree);
        fetch.wait()?;
        unpack.wait()?;
        self.lock().processes.retain(|(_, pid)| !pids.contains(pid));
        Ok(())
    }

    /// Runs a program without a console window. The error is the last one it printed.
    pub fn run(&self, owner: u64, command: &mut Command, on_line: impl FnMut(&str)) -> Result<(), String> {
        self.run_with(owner, command, |pipe| each_line(pipe, on_line))
    }

    fn run_with(&self, owner: u64, command: &mut Command, read: impl FnOnce(std::process::ChildStdout)) -> Result<(), String> {
        let mut child = quiet(command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{}: {error}", command.get_program().display()))?;
        let pid = child.id();
        {
            let mut state = self.lock();
            // The owner may have been removed, or the window closed, while the program was starting.
            let exists = owner == 0 || state.group(owner).is_some() || state.video(owner).is_some();
            if state.closing || !exists {
                kill_tree(pid);
            }
            state.processes.push((owner, pid));
        }

        // Read both pipes at once: the program blocks when either one fills up.
        let stderr = child.stderr.take().unwrap();
        let error = thread::spawn(move || {
            let (mut last, mut error) = (String::new(), None);
            each_line(stderr, |line| match line.strip_prefix("ERROR: ") {
                Some(text) => error = Some(text.to_owned()),
                None if !line.is_empty() => last = line.to_owned(),
                None => {}
            });
            error.unwrap_or(last)
        });
        read(child.stdout.take().unwrap());
        let error = error.join().unwrap_or_default();
        let exit = child.wait();
        self.lock().processes.retain(|(_, other)| *other != pid);
        match exit {
            Ok(exit) if exit.success() => Ok(()),
            Ok(exit) if error.is_empty() => Err(format!("Stopped unexpectedly ({exit})")),
            Ok(_) => Err(error),
            Err(error) => Err(error.to_string()),
        }
    }
}

fn format_args(options: Options) -> Vec<String> {
    let mut args = match options.format {
        Format::Mp4 => vec!["-t", "mp4"],
        Format::Mp3 => vec!["-t", "mp3"],
        Format::Wav => vec!["-f", "ba/b", "-x", "--audio-format", "wav"],
        Format::Flac => vec!["-f", "ba/b", "-x", "--audio-format", "flac"],
    };
    let limit = format!("res:{}", options.height);
    // A WAV can't hold a picture.
    if options.cover && matches!(options.format, Format::Mp3 | Format::Flac) {
        args.push("--embed-thumbnail");
    }
    if options.format == Format::Mp4 && options.height > 0 {
        // The nearest size below the limit, or the smallest one when all are above it. The last -S counts first.
        args.extend(["-S", &limit]);
    }
    args.into_iter().map(str::to_owned).collect()
}

/// Says what went wrong and what to do. Messages without a plain version are shown as they are.
pub fn plain_error(error: &str) -> String {
    let known = [
        ("confirm your age", "This video is age-restricted, so Djer can't download it."),
        ("not a bot", "YouTube has paused downloads from your connection. Wait an hour, then try again."),
        ("Private video", "This video is private. Ask its owner for access, or choose another."),
        ("video is unavailable", "This video isn't available. Check the link in your browser."),
        ("Video unavailable", "This video isn't available. Check the link in your browser."),
        ("does not exist", "This playlist doesn't exist or is private. Check the link in your browser."),
        ("Unsupported URL", "Djer can't find a video at this link. Copy the link of the video itself."),
        ("No space left", "This disk is full. Free some space, then try again."),
        ("Could not resolve host", "There is no internet connection. Check it, then try again."),
        ("Could not connect", "There is no internet connection. Check it, then try again."),
        ("getaddrinfo failed", "There is no internet connection. Check it, then try again."),
        ("timed out", "The connection was too slow. Check your internet, then try again."),
    ];
    match known.iter().find(|(part, _)| error.contains(part)) {
        Some((_, text)) => (*text).to_owned(),
        None => error.to_owned(),
    }
}

/// The link in a word, also when it was typed without "https://".
pub fn as_link(word: &str) -> Option<String> {
    if word.starts_with("https://") || word.starts_with("http://") {
        return Some(word.to_owned());
    }
    let sites = ["www.", "youtube.com/", "m.youtube.com/", "music.youtube.com/", "youtu.be/"];
    sites.iter().any(|site| word.starts_with(site)).then(|| format!("https://{word}"))
}

/// YouTube adds an endless auto-generated "mix" to many video links. Only the video is wanted then.
fn is_mix(link: &str) -> bool {
    link.contains("list=RD") && (link.contains("v=") || link.contains("youtu.be/"))
}

/// Reads one line made by `LOOKUP` into a playlist name (empty if none) and a video.
fn parse_lookup(line: &str) -> Option<(String, Video)> {
    let fields: Vec<&str> = line.splitn(6, '\t').collect();
    let [id, url, site, duration, playlist, title] = fields[..] else { return None };
    let thumbnail = match site {
        "Youtube" => format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
        _ => String::new(),
    };
    let video = Video {
        url: url.to_owned(),
        thumbnail,
        title: title.to_owned(),
        // yt-dlp writes less than a minute as plain seconds.
        duration: if duration.len() < 3 && !duration.is_empty() { format!("0:{duration:0>2}") } else { duration.to_owned() },
        selected: true,
        ..Default::default()
    };
    Some((playlist.to_owned(), video))
}

/// Reads one line made by `PROGRESS`.
fn parse_progress(line: &str) -> Option<f32> {
    Some(line.strip_prefix("PROG\t")?.trim().trim_end_matches('%').parse().unwrap_or(0.0))
}

/// Decodes lossily so one odd byte cannot stop the reading and stall the program.
fn each_line(pipe: impl Read, mut f: impl FnMut(&str)) {
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::new();
    while matches!(reader.read_until(b'\n', &mut line), Ok(n) if n > 0) {
        f(String::from_utf8_lossy(&line).trim_end());
        line.clear();
    }
}

/// yt-dlp.exe runs as a parent and child pair plus ffmpeg, so killing one process is not enough.
#[cfg(windows)]
pub fn kill_tree(pid: u32) {
    let _ = quiet(Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()])).output();
}

/// `quiet` gave the program and everything it starts one group, with the program's own number.
#[cfg(unix)]
pub fn kill_tree(pid: u32) {
    let _ = Command::new("sh").arg("-c").arg(format!("kill -9 -{pid}")).output();
}

/// Starts a program without a console window.
#[cfg(windows)]
pub fn quiet(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000)
}

#[cfg(unix)]
pub fn quiet(command: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    command.process_group(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const ZOO: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";

    const MP3: Options = Options { format: Format::Mp3, height: 0, cover: true, open_when_done: false, analyse: true };

    #[test]
    fn options_apply_to_their_own_format() {
        assert_eq!(format_args(Options { height: 720, ..MP3 }), ["-t", "mp3", "--embed-thumbnail"]);
        let mp4 = Options { format: Format::Mp4, height: 720, ..MP3 };
        assert_eq!(format_args(mp4), ["-t", "mp4", "-S", "res:720"]);
        assert_eq!(format_args(Options::default()), ["-t", "mp4"]);
    }

    #[test]
    fn reads_progress() {
        assert_eq!(parse_progress("PROG\t  45.5%"), Some(45.5));
        assert_eq!(parse_progress("PROG\tN/A%"), Some(0.0));
        assert_eq!(parse_progress("[youtube] Extracting URL"), None);
    }

    #[test]
    fn reads_lookup() {
        let (playlist, video) = parse_lookup("abc\thttps://y/abc\tYoutube\t2:43\tMix\tA\tB").unwrap();
        assert_eq!((playlist.as_str(), video.title.as_str(), video.duration.as_str()), ("Mix", "A\tB", "2:43"));
        assert_eq!(video.thumbnail, "https://i.ytimg.com/vi/abc/mqdefault.jpg");
        assert!(video.selected);
        assert_eq!(parse_lookup("a\tu\tYoutube\t9\t\tT").unwrap().1.duration, "0:09");
        assert!(parse_lookup("something else").is_none());
    }

    #[test]
    fn only_video_links_with_a_mix_skip_the_playlist() {
        assert!(is_mix("https://www.youtube.com/watch?v=abc&list=RDabc"));
        assert!(!is_mix("https://www.youtube.com/watch?v=abc&list=PLabc"));
        assert!(!is_mix("https://music.youtube.com/playlist?list=RDCLAK5uy"));
    }

    #[test]
    fn accepts_only_web_links() {
        assert_eq!(as_link("https://youtu.be/abc").unwrap(), "https://youtu.be/abc");
        assert_eq!(as_link("youtu.be/abc").unwrap(), "https://youtu.be/abc");
        assert_eq!(as_link("--exec=calc"), None);
        assert_eq!(as_link("file:///C:/x"), None);
    }

    #[test]
    fn only_selected_videos_are_queued() {
        let queue = Queue::new(|| {}, false);
        let video = |id, selected| Video { id, selected, ..Default::default() };
        queue.lock().groups.push(Group { id: 1, videos: vec![video(2, true), video(3, false)], ..Default::default() });
        queue.lock().workers = 1; // Keeps the test from starting a download.
        queue.start(MP3, Path::new(r"C:\Music"), 1);
        let mut state = queue.lock();
        assert_eq!(state.video(2).unwrap().status, Status::Queued);
        assert_eq!(state.video(2).unwrap().folder, Path::new(r"C:\Music"));
        assert_eq!(state.video(3).unwrap().status, Status::Ready);
        assert_eq!(state.selected(), 0);
    }

    fn wait_until(what: &str, seconds: u64, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed().as_secs() < seconds, "timed out: {what}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn looked_up(queue: &Queue) -> bool {
        let state = queue.lock();
        state.groups.iter().filter_map(|group| group.error.as_ref()).for_each(|error| println!("{error}"));
        state.groups.iter().all(|group| !group.loading)
    }

    fn temp_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("djer-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn files(folder: &Path, extension: &str) -> usize {
        std::fs::read_dir(folder)
            .unwrap()
            .filter(|file| file.as_ref().unwrap().path().extension().is_some_and(|e| e == extension))
            .count()
    }

    /// Needs the internet, and sets the tools up on the first run. Run with: cargo test -- --ignored
    #[test]
    #[ignore]
    fn downloads_mp3_and_mp4_and_reports_bad_links() {
        let folder = temp_folder("Müsic");
        let queue = Queue::new(|| {}, false);
        queue.add_link("https://www.youtube.com/watch?v=aaaaaaaaaaa");
        queue.add_link(ZOO);
        wait_until("lookup", 300, || looked_up(&queue));
        assert!(queue.lock().groups[0].error.is_some());
        assert_eq!(queue.lock().groups[1].videos[0].title, "Me at the zoo");
        queue.start(MP3, &folder, 2);

        // Added while the first one runs: must wait for its own click on Download.
        queue.add_link(ZOO);
        wait_until("second lookup", 60, || looked_up(&queue));
        wait_until("mp3", 90, || queue.lock().workers == 0);
        assert_eq!(queue.lock().groups[1].videos[0].status, Status::Done);
        assert_eq!(queue.lock().groups[2].videos[0].status, Status::Ready);
        assert!(queue.lock().groups[2].videos[0].saved.is_empty());
        assert!(queue.lock().history[0].file.is_file());
        assert_eq!((files(&folder, "mp3"), files(&folder, "mp4")), (1, 0));

        queue.start(Options::default(), &folder, 1);
        wait_until("mp4", 90, || queue.lock().workers == 0);
        assert_eq!((files(&folder, "mp3"), files(&folder, "mp4")), (1, 1));
        queue.add_link(ZOO);
        wait_until("third lookup", 60, || looked_up(&queue));
        assert!(queue.lock().groups[3].videos[0].saved.starts_with("Already saved as MP4 on"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore]
    fn searches_and_saves_a_flac_and_a_wav_together() {
        let folder = temp_folder("search");
        let queue = Queue::new(|| {}, false);
        queue.search("me at the zoo");
        wait_until("search", 300, || looked_up(&queue));
        {
            let group = &queue.lock().groups[0];
            assert_eq!((group.videos.len(), group.title.as_str()), (10, "Results for “me at the zoo”"));
            assert!(group.videos.iter().all(|video| !video.selected));
        }
        queue.add_link(ZOO);
        queue.add_link(ZOO);
        wait_until("lookup", 60, || looked_up(&queue));
        let ids: Vec<u64> = queue.lock().groups[1..].iter().map(|group| group.videos[0].id).collect();
        queue.select(ids[1], false);
        queue.start(Options { format: Format::Flac, ..MP3 }, &folder, 2);
        queue.select(ids[1], true);
        queue.start(Options { format: Format::Wav, ..MP3 }, &folder, 2);
        assert_eq!(queue.lock().workers, 2);
        wait_until("both", 90, || queue.lock().workers == 0);
        assert_eq!((files(&folder, "flac"), files(&folder, "wav")), (1, 1));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn listening_starts_and_stops() {
        let queue = Queue::new(|| {}, false);
        queue.add_link(ZOO);
        wait_until("lookup", 300, || looked_up(&queue));
        let id = queue.lock().groups[0].videos[0].id;
        queue.listen(id);
        wait_until("sound", 60, || queue.lock().listening == Some((id, true)));
        queue.listen(id);
        assert_eq!(queue.lock().listening, None);
        wait_until("the end", 10, || queue.lock().processes.is_empty());
    }

    #[test]
    #[ignore]
    fn playlist_is_preselected_and_cancel_stops_it() {
        let folder = temp_folder("playlist");
        let queue = Queue::new(|| {}, false);
        queue.add_link("https://www.youtube.com/playlist?list=PL6IaIsEjSbf96XFRuNccS_RuEXwNdsoEu");
        wait_until("lookup", 300, || looked_up(&queue));
        let (group, ids) = {
            let state = queue.lock();
            let group = &state.groups[0];
            assert_eq!((group.title.as_str(), group.videos.len()), ("JODA15", 4));
            assert!(group.videos.iter().all(|video| video.selected));
            (group.id, group.videos.iter().map(|video| video.id).collect::<Vec<_>>())
        };
        // Keep only the last video.
        ids[..3].iter().for_each(|id| queue.select(*id, false));
        queue.start(MP3, &folder, 2);
        wait_until("one video", 90, || queue.lock().workers == 0);
        assert_eq!(files(&folder, "mp3"), 1);

        queue.select_group(group, true);
        queue.start(MP3, &folder, 2);
        wait_until("a running download", 60, || {
            queue.lock().videos().any(|video| matches!(video.status, Status::Running(p) if p > 0.0))
        });
        queue.remove(group);
        wait_until("cancel", 10, || queue.lock().workers == 0);
        assert!(queue.lock().processes.is_empty());
        assert_eq!(files(&folder, "mp3"), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
