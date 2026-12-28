//! What Djer remembers between starts: the folder list and the settings.

use crate::tools;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    /// Shown in the list. The folder on the disk keeps its own name.
    pub name: String,
}

impl Folder {
    pub fn new(path: PathBuf) -> Self {
        Self { name: disk_name(&path), path }
    }

    /// Reads a path, or a path and a name with a tab between them.
    fn read(line: &str) -> Self {
        match line.split_once('\t') {
            Some((path, name)) => Self { path: path.into(), name: name.to_owned() },
            None => Self::new(line.into()),
        }
    }

    fn write(&self) -> String {
        let path = self.path.display();
        if self.name == disk_name(&self.path) { path.to_string() } else { format!("{path}\t{}", self.name) }
    }
}

pub fn disk_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The saved folders, or Downloads the first time.
pub fn load_folders() -> Vec<Folder> {
    match std::fs::read_to_string(tools::data_dir().join("folders.txt")) {
        Ok(text) => text.lines().filter(|line| !line.is_empty()).map(Folder::read).collect(),
        Err(_) => {
            let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
            home.map(|home| Folder::new(home.join("Downloads"))).into_iter().collect()
        }
    }
}

/// Returns whether it worked.
pub fn save_folders(folders: &[Folder]) -> bool {
    save("folders.txt", &folders.iter().map(Folder::write).collect::<Vec<_>>().join("\n"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub look: Look,
    /// Index into `theme::ACCENTS`.
    pub accent: usize,
    pub animations: bool,
    /// The most lines a video may have, or 0 for no limit.
    pub height: u32,
    pub cover: bool,
    pub open_when_done: bool,
    /// How many downloads run at the same time.
    pub at_once: usize,
    /// Finds the tempo and key of every download.
    pub analyse: bool,
    /// Whether the welcome has been seen to its end.
    pub welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { look: Look::System, accent: 0, animations: true, height: 0, cover: false, open_when_done: false, at_once: 1, analyse: true, welcomed: false }
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::read(&std::fs::read_to_string(tools::data_dir().join("settings.txt")).unwrap_or_default())
    }

    /// Returns whether it worked.
    pub fn save(&self) -> bool {
        save("settings.txt", &self.write())
    }

    /// Anything missing or unknown keeps its default.
    pub fn read(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "look" if value == "light" => settings.look = Look::Light,
                "look" if value == "dark" => settings.look = Look::Dark,
                "accent" => settings.accent = value.parse().unwrap_or(0),
                "animations" => settings.animations = value != "false",
                "height" => settings.height = value.parse().unwrap_or(0),
                "cover" => settings.cover = value == "true",
                "at_once" => settings.at_once = value.parse().unwrap_or(1).clamp(1, 3),
                "analyse" => settings.analyse = value != "false",
                "welcomed" => settings.welcomed = value == "true",
                "open_when_done" => settings.open_when_done = value == "true",
                _ => {}
            }
        }
        settings
    }

    pub fn write(&self) -> String {
        let Self { look, accent, animations, height, cover, open_when_done, at_once, analyse, welcomed } = self;
        let look = match look {
            Look::System => "system",
            Look::Light => "light",
            Look::Dark => "dark",
        };
        format!(
            "look={look}\naccent={accent}\nanimations={animations}\nheight={height}\ncover={cover}\nopen_when_done={open_when_done}\nat_once={at_once}\nanalyse={analyse}\nwelcomed={welcomed}\n"
        )
    }
}

/// One finished download.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Year, month and day: "2026-12-24".
    pub date: String,
    pub url: String,
    pub title: String,
    pub format: String,
    pub file: PathBuf,
    /// Tempo and key, such as "128 BPM" and "8A Am". Empty when unknown.
    pub tempo: String,
    pub key: String,
}

impl Entry {
    fn read(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        let [date, url, title, format, file, tempo, key] = fields[..] else { return None };
        let [date, url, title, format, tempo, key] = [date, url, title, format, tempo, key].map(str::to_owned);
        Some(Self { date, url, title, format, file: file.into(), tempo, key })
    }

    fn write(&self) -> String {
        let Self { date, url, title, format, file, tempo, key } = self;
        [date, url, title, format, &file.display().to_string(), tempo, key].map(|field| field.replace(['\t', '\n'], " ")).join("\t")
    }

    /// "24 Dec 2026"
    pub fn day(&self) -> String {
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let numbers: Vec<usize> = self.date.split('-').filter_map(|part| part.parse().ok()).collect();
        match numbers[..] {
            [year, month @ 1..=12, day] => format!("{day} {} {year}", MONTHS[month - 1]),
            _ => self.date.clone(),
        }
    }
}

#[cfg(windows)]
pub fn today() -> String {
    // SAFETY: takes nothing and returns a plain value.
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

#[cfg(unix)]
pub fn today() -> String {
    let date = std::process::Command::new("date").arg("+%F").output();
    date.map(|date| String::from_utf8_lossy(&date.stdout).trim().to_owned()).unwrap_or_default()
}

pub fn load_history() -> Vec<Entry> {
    let text = std::fs::read_to_string(tools::data_dir().join("history.txt")).unwrap_or_default();
    text.lines().filter_map(Entry::read).collect()
}

/// Adds a line to the file, so that a long history is not written again each time.
pub fn add_to_history(entry: &Entry) {
    use std::io::Write;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(tools::data_dir().join("history.txt"));
    // The song itself is saved, so a missing line is not worth an error.
    let _ = file.and_then(|mut file| writeln!(file, "{}", entry.write()));
}

/// Returns whether it worked.
pub fn clear_history() -> bool {
    save_history(&[])
}

/// Writes the whole history again. Returns whether it worked.
pub fn save_history(history: &[Entry]) -> bool {
    let text: String = history.iter().map(|entry| entry.write() + "\n").collect();
    save("history.txt", &text)
}

fn save(file: &str, text: &str) -> bool {
    let dir = tools::data_dir();
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(file), text)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)] // Only the Windows app has these, and Linux reads the path another way.
    fn folders_keep_their_names() {
        let mut folder = Folder::read(r"D:\Songs");
        assert_eq!((folder.name.as_str(), folder.write().as_str()), ("Songs", r"D:\Songs"));
        folder.name = "For the car".into();
        assert_eq!(Folder::read(&folder.write()), folder);
    }

    #[test]
    fn history_survives_a_restart() {
        let mut entry = Entry {
            date: "2026-12-04".into(),
            url: "https://y/1".into(),
            title: "A\tB".into(),
            format: "MP3".into(),
            file: r"D:\Songs\A.mp3".into(),
            tempo: "128 BPM".into(),
            key: String::new(),
        };
        let read = Entry::read(&entry.write()).unwrap();
        entry.title = "A B".into();
        assert_eq!(read, entry);
        assert_eq!(read.day(), "4 Dec 2026");
        assert_eq!(Entry::read("something else"), None);
    }

    #[test]
    fn settings_survive_a_restart_and_bad_lines() {
        let settings =
            Settings { look: Look::Dark, accent: 2, animations: false, height: 720, cover: true, open_when_done: true, at_once: 3, analyse: false, welcomed: true };
        assert_eq!(Settings::read(&settings.write()), settings);
        assert_eq!(Settings::read("height=lots\nnonsense\nlook=pink"), Settings::default());
    }
}
