//! Djer in the browser. It shares the Windows app's queue, history, and tempo and key finder.
//! It has no login of its own: umbrelOS asks for the Umbrel password in front of it.

#[path = "../../src/analyse.rs"]
mod analyse;
#[path = "../../src/download.rs"]
#[allow(dead_code)]
mod download;
#[path = "../../src/saved.rs"]
#[allow(dead_code)]
mod saved;
mod tools;

use download::{Format, Options, Queue, Status, plain_error};
use saved::Settings;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

struct App {
    queue: Queue,
    settings: Mutex<Settings>,
}

type Reply = Response<Box<dyn Read + Send>>;

fn main() {
    let downloads = tools::downloads_dir();
    fs::create_dir_all(&downloads).unwrap_or_else(|error| panic!("{}: {error}", downloads.display()));
    // Sounds of an earlier start, which may have had the same process number.
    let _ = fs::remove_dir_all(download::sounds_dir());
    let app = Arc::new(App { queue: Queue::new(|| {}, true), settings: Mutex::new(Settings::load()) });
    app.queue.prepare_tools();
    let address = std::env::var("DJER_ADDRESS").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let server = Server::http(&address).unwrap_or_else(|error| panic!("{address}: {error}"));
    println!("Djer {} listens on {address}", env!("CARGO_PKG_VERSION"));
    for request in server.incoming_requests() {
        let app = app.clone();
        thread::spawn(move || app.answer(request));
    }
}

impl App {
    fn answer(&self, mut request: Request) {
        let path = request.url().split('?').next().unwrap_or_default().to_owned();
        let range = request.headers().iter().find(|header| header.field.equiv("Range")).map(|header| header.value.to_string());
        let reply = match request.method() {
            Method::Get => self.get(&path, range.as_deref()),
            // Another site can't send this header, so it can't use the visitor's login to change something.
            Method::Post if request.headers().iter().any(|header| header.field.equiv("X-Djer")) => {
                let mut body = String::new();
                match request.as_reader().take(64 * 1024).read_to_string(&mut body) {
                    Ok(_) => self.post(&path, &body),
                    Err(_) => empty(400),
                }
            }
            _ => empty(403),
        };
        let reply = reply
            .with_header(header("X-Content-Type-Options", "nosniff"))
            .with_header(header("Referrer-Policy", "no-referrer"))
            .with_header(header("Content-Security-Policy", "default-src 'self'; img-src 'self' data: https://i.ytimg.com; frame-ancestors 'self'"));
        // An error here only means that the browser has gone.
        let _ = request.respond(reply);
    }

    fn get(&self, path: &str, range: Option<&str>) -> Reply {
        match path {
            "/" => file("text/html; charset=utf-8", include_bytes!("../web/index.html")),
            "/app.css" => file("text/css; charset=utf-8", include_bytes!("../web/app.css")),
            "/app.js" => file("text/javascript; charset=utf-8", include_bytes!("../web/app.js")),
            "/icon.svg" => file("image/svg+xml", include_bytes!("../../assets/icon.svg")),
            "/icon.png" => file("image/png", include_bytes!("../../assets/icon.png")),
            "/geist-400.ttf" => file("font/ttf", include_bytes!("../../assets/fonts/Geist-Regular.ttf")),
            "/geist-500.ttf" => file("font/ttf", include_bytes!("../../assets/fonts/Geist-Medium.ttf")),
            "/geist-600.ttf" => file("font/ttf", include_bytes!("../../assets/fonts/Geist-SemiBold.ttf")),
            "/geist-mono.ttf" => file("font/ttf", include_bytes!("../../assets/fonts/GeistMono-Regular.ttf")),
            "/api/state" => json_reply(&self.state()),
            "/api/history" => json_reply(&self.history()),
            _ => {
                let numbered = |start| path.strip_prefix(start).and_then(|number: &str| number.parse::<u64>().ok());
                if let Some(id) = numbered("/api/listen/") {
                    self.listen(id, range)
                } else if let Some(id) = numbered("/api/sound/") {
                    self.sound(id)
                } else if let Some(index) = numbered("/api/file/") {
                    self.file(index as usize)
                } else {
                    empty(404)
                }
            }
        }
    }

    fn post(&self, path: &str, body: &str) -> Reply {
        let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
        let id = first.parse().unwrap_or(0);
        match path {
            "/api/add" => return json_reply(&json!({ "rest": self.queue.add(body) })),
            "/api/select" => self.queue.select(id, rest == "true"),
            "/api/select-group" => self.queue.select_group(id, rest == "true"),
            "/api/remove" => self.queue.remove(id),
            "/api/prepare" => self.queue.prepare_tools(),
            "/api/start" => {
                let format = [Format::Mp4, Format::Mp3, Format::Wav, Format::Flac].into_iter().find(|format| format.name() == first);
                let (Some(format), true) = (format, folders().iter().any(|folder| folder == rest)) else { return empty(400) };
                let Settings { height, cover, analyse, at_once, .. } = *self.settings.lock().unwrap();
                let options = Options { format, height, cover, analyse, open_when_done: false };
                self.queue.start(options, &tools::downloads_dir().join(rest), at_once);
            }
            "/api/folder" => {
                let name = body.trim();
                if !good_name(name) {
                    return empty(400);
                }
                if fs::create_dir_all(tools::downloads_dir().join(name)).is_err() {
                    return empty(500);
                }
            }
            "/api/rename-folder" => return empty(self.rename_folder(first, rest.trim())),
            "/api/delete-folder" => return empty(self.delete_folder(body)),
            "/api/settings" => {
                let settings = Settings::read(body);
                let saved = settings.save();
                *self.settings.lock().unwrap() = settings;
                if !saved {
                    return empty(500);
                }
            }
            "/api/clear-history" => {
                if !saved::clear_history() {
                    return empty(500);
                }
                self.queue.lock().history.clear();
            }
            _ => return empty(404),
        }
        empty(204)
    }

    fn state(&self) -> Value {
        let settings: serde_json::Map<String, Value> = {
            let text = self.settings.lock().unwrap().write();
            text.lines().filter_map(|line| line.split_once('=')).map(|(key, value)| (key.to_owned(), value.into())).collect()
        };
        let folders = folders();
        let state = self.queue.lock();
        let groups: Vec<Value> = state.groups.iter().map(|group| {
            let videos: Vec<Value> = group.videos.iter().map(|video| {
                let (status, percent, error) = match &video.status {
                    Status::Ready => ("ready", 0.0, String::new()),
                    Status::Queued => ("queued", 0.0, String::new()),
                    Status::Running(percent) => ("running", *percent, String::new()),
                    Status::Done => ("done", 100.0, String::new()),
                    Status::Failed(error) => ("failed", 0.0, plain_error(error)),
                };
                json!({
                    "id": video.id, "title": video.title, "thumbnail": video.thumbnail, "duration": video.duration,
                    "selected": video.selected && video.can_select(), "status": status, "percent": percent, "error": error,
                    "format": video.options.format.name(), "folder": folder_name(&video.folder),
                    "tempo": video.tempo, "key": video.key, "saved": video.saved,
                })
            }).collect();
            json!({
                "id": group.id, "link": group.link, "title": group.title, "loading": group.loading, "search": group.search,
                "error": group.error.as_deref().map(plain_error), "videos": videos,
            })
        }).collect();
        let setup = match &state.setup {
            None => Value::Null,
            Some(Ok(step)) => json!({ "step": step }),
            Some(Err(error)) => json!({ "error": plain_error(error) }),
        };
        json!({ "version": env!("CARGO_PKG_VERSION"), "groups": groups, "setup": setup, "folders": folders, "settings": settings })
    }

    /// The newest first.
    fn history(&self) -> Value {
        let history = self.queue.lock().history.clone();
        history.iter().enumerate().rev().map(|(index, entry)| {
            json!({
                "index": index, "title": entry.title, "format": entry.format, "day": entry.day(),
                "tempo": entry.tempo, "key": entry.key, "there": entry.file.is_file(),
            })
        }).collect()
    }

    /// Fetches a video's sound, so that `listen` can play it.
    fn sound(&self, id: u64) -> Reply {
        let error = self.queue.sound(id, |_| {}).err();
        json_reply(&json!({ "error": error.as_deref().map(plain_error) }))
    }

    /// Any part of the sound, because the browser asks for the part that the visitor skips to.
    fn listen(&self, id: u64, range: Option<&str>) -> Reply {
        let Ok(sound) = self.queue.sound(id, |_| {}) else { return empty(404) };
        let Ok(mut file) = File::open(&sound.file) else { return empty(404) };
        let size = file.metadata().map_or(0, |file| file.len());
        let kind = match sound.file.extension().and_then(|end| end.to_str()) {
            Some("m4a" | "mp4") => "audio/mp4",
            Some("webm") => "audio/webm",
            _ => "audio/mpeg",
        };
        let (status, first, length) = match range.map(|range| part(range, size)) {
            None => (200, 0, size),
            Some(Some((first, length))) => (206, first, length),
            Some(None) => return empty(416).with_header(header("Content-Range", &format!("bytes */{size}"))),
        };
        if file.seek(SeekFrom::Start(first)).is_err() {
            return empty(500);
        }
        let mut headers = vec![header("Content-Type", kind), header("Accept-Ranges", "bytes"), header("Cache-Control", "no-store")];
        if status == 206 {
            headers.push(header("Content-Range", &format!("bytes {first}-{}/{size}", first + length - 1)));
        }
        Response::new(StatusCode(status), headers, file.take(length), Some(length as usize), None).with_chunked_threshold(usize::MAX).boxed()
    }

    /// Gives a folder another name, also in the list and in the history.
    fn rename_folder(&self, old: &str, new: &str) -> u16 {
        if old.is_empty() || !folders().iter().any(|folder| folder == old) || !good_name(new) {
            return 400;
        }
        let (from, to) = (tools::downloads_dir().join(old), tools::downloads_dir().join(new));
        let mut state = self.queue.lock();
        if to.exists() {
            return 409;
        }
        if state.groups.iter().flat_map(|group| &group.videos).any(|video| video.folder == from && matches!(video.status, Status::Queued | Status::Running(_))) {
            return 423;
        }
        if fs::rename(&from, &to).is_err() {
            return 500;
        }
        for video in state.groups.iter_mut().flat_map(|group| &mut group.videos).filter(|video| video.folder == from) {
            video.folder = to.clone();
        }
        for entry in &mut state.history {
            if let Ok(rest) = entry.file.strip_prefix(&from) {
                entry.file = to.join(rest);
            }
        }
        // The songs have moved either way, so a history that can't be written is no reason to say that it failed.
        saved::save_history(&state.history);
        204
    }

    /// Only an empty one, so no song is ever lost this way.
    fn delete_folder(&self, name: &str) -> u16 {
        if name.is_empty() || !folders().iter().any(|folder| folder == name) {
            return 400;
        }
        if fs::remove_dir(tools::downloads_dir().join(name)).is_ok() { 204 } else { 409 }
    }

    /// Sends a finished download to the visitor's own computer.
    fn file(&self, index: usize) -> Reply {
        let Some(path) = self.queue.lock().history.get(index).map(|entry| entry.file.clone()) else { return empty(404) };
        // The history is a file that could have been changed, so nothing outside the downloads is given away.
        let inside = path.canonicalize().is_ok_and(|path| tools::downloads_dir().canonicalize().is_ok_and(|root| path.starts_with(root)));
        let Some(file) = inside.then(|| File::open(&path).ok()).flatten() else { return empty(404) };
        let name = percent_encoded(&path.file_name().unwrap_or_default().to_string_lossy());
        Response::from_file(file)
            .with_chunked_threshold(usize::MAX) // Tells the browser the size, so it can show progress.
            .with_header(header("Content-Type", "application/octet-stream"))
            .with_header(header("Content-Disposition", &format!("attachment; filename*=UTF-8''{name}")))
            .boxed()
    }
}

/// The part of a file that "bytes=10-19", "bytes=10-" or "bytes=-10" asks for, as its first byte and its length.
fn part(range: &str, size: u64) -> Option<(u64, u64)> {
    let (first, last) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (first, last) = match (first.parse::<u64>(), last.parse::<u64>()) {
        (Ok(first), Ok(last)) => (first, last.min(size.checked_sub(1)?)),
        (Ok(first), Err(_)) if last.is_empty() => (first, size.checked_sub(1)?),
        (Err(_), Ok(count)) if first.is_empty() => (size.saturating_sub(count), size.checked_sub(1)?),
        _ => return None,
    };
    (first <= last).then(|| (first, last - first + 1))
}

/// The downloads folder itself as "", then the folders in it.
fn folders() -> Vec<String> {
    let entries = fs::read_dir(tools::downloads_dir()).into_iter().flatten().flatten();
    let names = entries.filter(|entry| entry.path().is_dir()).filter_map(|entry| entry.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(|name| good_name(name)).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.insert(0, String::new());
    names
}

fn folder_name(path: &Path) -> String {
    let inside = path.strip_prefix(tools::downloads_dir()).unwrap_or(path);
    if inside == PathBuf::new() { "Djer".into() } else { inside.display().to_string() }
}

/// Whether this can be one folder's name, also on Windows.
fn good_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 60
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.contains(|letter: char| letter.is_control() || "/\\<>:\"|?*".contains(letter))
}

fn percent_encoded(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("only plain letters")
}

fn data(kind: &str, bytes: Vec<u8>) -> Reply {
    Response::new(StatusCode(200), vec![header("Content-Type", kind), header("Cache-Control", "no-cache")], Cursor::new(bytes.clone()), Some(bytes.len()), None).boxed()
}

fn file(kind: &str, bytes: &'static [u8]) -> Reply {
    data(kind, bytes.to_vec())
}

fn json_reply(value: &Value) -> Reply {
    data("application/json", value.to_string().into_bytes())
}

fn empty(status: u16) -> Reply {
    Response::empty(status).boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_name_stays_in_the_downloads() {
        assert!(["Songs", "Песни", "For the car 2"].into_iter().all(good_name));
        assert!(!["", "..", ".hidden", "a/b", "a\\b", "C:", "a.", "a\nb"].into_iter().any(good_name));
    }

    #[test]
    fn a_browser_gets_the_part_it_asks_for() {
        assert_eq!(part("bytes=0-", 100), Some((0, 100)));
        assert_eq!(part("bytes=10-19", 100), Some((10, 10)));
        assert_eq!(part("bytes=90-500", 100), Some((90, 10)));
        assert_eq!(part("bytes=-10", 100), Some((90, 10)));
        for wrong in ["bytes=100-", "bytes=20-10", "bytes=-", "bytes=-0", "bytes=a-b", "10-19"] {
            assert_eq!(part(wrong, 100), None, "{wrong}");
        }
        assert_eq!(part("bytes=0-", 0), None);
    }

    #[test]
    fn any_file_name_fits_in_a_header() {
        assert_eq!(percent_encoded("Я a\"\n.mp3"), "%D0%AF%20a%22%0A%2Emp3");
    }
}
