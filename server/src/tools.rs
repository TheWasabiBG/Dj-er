//! The programs of the image: yt-dlp, ffmpeg and Deno. They stand in for the Windows app's own copies.

use crate::download::Queue;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn setting(name: &str, otherwise: &str) -> PathBuf {
    std::env::var_os(name).unwrap_or_else(|| otherwise.into()).into()
}

/// Settings, history and yt-dlp.
pub fn data_dir() -> PathBuf {
    setting("DJER_DATA", "/data")
}

/// Everything Djer downloads.
pub fn downloads_dir() -> PathBuf {
    setting("DJER_DOWNLOADS", "/downloads")
}

/// A copy that can update itself, which the one in the image can't.
fn own_yt_dlp() -> PathBuf {
    data_dir().join("yt-dlp")
}

pub fn yt_dlp() -> Command {
    let mut command = Command::new(own_yt_dlp());
    // The files are often opened from Windows over the network, which forbids some letters in names.
    command.args(["--ignore-config", "--encoding", "utf-8", "--color", "never", "--windows-filenames"]);
    command
}

pub fn ffmpeg() -> Command {
    let mut command = Command::new("ffmpeg");
    command.args(["-hide_banner", "-loglevel", "error"]);
    command
}

/// Makes sure that yt-dlp is there and not old. YouTube changes often and breaks old versions.
pub fn prepare(queue: &Queue) -> Result<(), String> {
    static BUSY: Mutex<()> = Mutex::new(());
    let _busy = BUSY.lock().unwrap();
    let own = own_yt_dlp();
    let checked = fs::metadata(&own).and_then(|file| file.modified());
    if checked.as_ref().is_ok_and(|time| time.elapsed().is_ok_and(|age| age < WEEK)) {
        return Ok(());
    }
    queue.set_setup(Some(Ok("Checking for updates")));
    let result = if checked.is_err() { copy(&own) } else { Ok(()) };
    if result.is_ok() {
        // Being offline must not stop the app. The time says when it was last checked.
        let _ = queue.run(0, yt_dlp().arg("-U"), |_| {});
        let _ = fs::File::open(&own).and_then(|file| file.set_modified(SystemTime::now()));
    }
    queue.set_setup(result.as_ref().err().map(|error| Err(error.clone())));
    result
}

fn copy(own: &Path) -> Result<(), String> {
    let part = own.with_extension("part");
    fs::copy(setting("DJER_YT_DLP", "/opt/yt-dlp"), &part)
        .and_then(|_| fs::rename(&part, own))
        .map_err(|error| format!("{}: {error}", own.display()))
}

/// Only the Windows app shows folders.
pub fn open_folder(_: &Path) {}
