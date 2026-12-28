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

use download::{Format, Options, Queue, Status, kill_tree, plain_error, quiet};
use saved::Settings;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};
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
        let reply = match request.method() {
            Method::Get => self.get(&path),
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

    fn get(&self, path: &str) -> Reply {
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
                    self.listen(id)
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

    /// The video's sound as MP3, while it is still coming in.
    fn listen(&self, id: u64) -> Reply {
        let Some(url) = self.queue.lock().video(id).map(|video| video.url.clone()) else { return empty(404) };
        if tools::prepare(&self.queue).is_err() {
            return empty(500);
        }
        match Sound::start(&url) {
            Ok(sound) => Response::new(StatusCode(200), vec![header("Content-Type", "audio/mpeg"), header("Cache-Control", "no-store")], Box::new(sound), None, None),
            Err(_) => empty(500),
        }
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

/// yt-dlp fetches the sound and ffmpeg makes MP3 of it, because every browser can play that.
struct Sound {
    fetch: Child,
    convert: Child,
    out: ChildStdout,
}

impl Sound {
    fn start(url: &str) -> std::io::Result<Self> {
        let mut fetch = quiet(&mut tools::yt_dlp())
            .args(["--quiet", "--no-playlist", "-f", "ba[ext=webm]/ba/b", "-o", "-", "--", url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let convert = quiet(&mut tools::ffmpeg())
            .args(["-i", "pipe:0", "-vn", "-b:a", "160k", "-f", "mp3", "pipe:1"])
            .stdin(fetch.stdout.take().unwrap())
            .stdout(Stdio::piped())
            .spawn();
        let mut convert = convert.inspect_err(|_| {
            kill_tree(fetch.id());
            let _ = fetch.wait();
        })?;
        let out = convert.stdout.take().unwrap();
        Ok(Self { fetch, convert, out })
    }
}

impl Read for Sound {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.out.read(buffer)
    }
}

/// Also when the visitor stops listening, because the browser then closes the connection.
impl Drop for Sound {
    fn drop(&mut self) {
        for program in [&mut self.fetch, &mut self.convert] {
            kill_tree(program.id());
            let _ = program.wait();
        }
    }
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
    fn any_file_name_fits_in_a_header() {
        assert_eq!(percent_encoded("Я a\"\n.mp3"), "%D0%AF%20a%22%0A%2Emp3");
    }
}
