//! Djer's own copies of yt-dlp, ffmpeg and Deno (yt-dlp needs Deno for YouTube).

use crate::download::Queue;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

const YT_DLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const FFMPEG: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl-shared.zip";
const DENO: &str = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip";
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// True once the tools are ready. Holding the lock makes every other thread wait for the setup.
static READY: Mutex<bool> = Mutex::new(false);

/// The portable version keeps everything in a folder beside the program.
pub fn data_dir() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("Djer Data")));
    if let Some(beside) = beside.filter(|folder| folder.is_dir()) {
        return beside;
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Djer")
}

fn bin_dir() -> PathBuf {
    data_dir().join("bin")
}

/// yt-dlp with the options every call needs.
pub fn yt_dlp() -> Command {
    let mut deno = std::ffi::OsString::from("deno:");
    deno.push(bin_dir().join("deno").join("deno.exe"));
    let mut command = Command::new(bin_dir().join("yt-dlp.exe"));
    command
        .args(["--ignore-config", "--encoding", "utf-8", "--color", "never", "--js-runtimes"])
        .arg(deno)
        .arg("--ffmpeg-location")
        .arg(bin_dir().join("ffmpeg"));
    command
}

pub fn ffmpeg() -> Command {
    let mut command = Command::new(bin_dir().join("ffmpeg").join("ffmpeg.exe"));
    command.args(["-hide_banner", "-loglevel", "error"]);
    command
}

/// Downloads whatever is missing. Safe to call again after a failure.
pub fn prepare(queue: &Queue) -> Result<(), String> {
    let mut ready = READY.lock().unwrap();
    if *ready {
        return Ok(());
    }
    let result = install(queue);
    queue.set_setup(match &result {
        Ok(()) => None,
        Err(error) => Some(Err(error.clone())),
    });
    *ready = result.is_ok();
    result
}

fn install(queue: &Queue) -> Result<(), String> {
    let bin = bin_dir();
    fs::create_dir_all(&bin).map_err(|error| format!("{}: {error}", bin.display()))?;

    let yt_dlp_exe = bin.join("yt-dlp.exe");
    if !yt_dlp_exe.exists() {
        queue.set_setup(Some(Ok("Getting ready, step 1 of 3 (24 MB, first time only)")));
        let part = bin.join("yt-dlp.part");
        queue.run(0, system("curl.exe").args(CURL).arg(&part).arg(YT_DLP), |_| {})?;
        fs::rename(&part, &yt_dlp_exe).map_err(|error| error.to_string())?;
    } else if fs::metadata(&yt_dlp_exe)
        .and_then(|file| file.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > WEEK))
    {
        // YouTube changes often and breaks old versions. Being offline must not stop the app.
        queue.set_setup(Some(Ok("Checking for updates")));
        let _ = queue.run(0, yt_dlp().arg("-U"), |_| {});
    }
    unzip(queue, "ffmpeg", FFMPEG, "Getting ready, step 2 of 3 (93 MB, first time only)", &[
        "--strip-components",
        "2",
        "--exclude",
        "*/ffplay.exe",
        "*/bin/*",
    ])?;
    unzip(queue, "deno", DENO, "Getting ready, step 3 of 3 (44 MB, first time only)", &[])
}

const CURL: [&str; 7] = ["--fail", "--location", "--silent", "--show-error", "--connect-timeout", "20", "--output"];

/// Installs a zip as a folder. The final rename means a half-finished install is never used.
fn unzip(queue: &Queue, name: &str, url: &str, text: &'static str, tar_args: &[&str]) -> Result<(), String> {
    let bin = bin_dir();
    let target = bin.join(name);
    if target.exists() {
        return Ok(());
    }
    queue.set_setup(Some(Ok(text)));
    let zip = bin.join(format!("{name}.zip"));
    let part = bin.join(format!("{name}.part"));
    queue.run(0, system("curl.exe").args(CURL).arg(&zip).arg(url), |_| {})?;
    let _ = fs::remove_dir_all(&part);
    fs::create_dir_all(&part).map_err(|error| error.to_string())?;
    queue.run(0, system("tar.exe").arg("-xf").arg(&zip).arg("-C").arg(&part).args(tar_args), |_| {})?;
    fs::rename(&part, &target).map_err(|error| error.to_string())?;
    let _ = fs::remove_file(&zip);
    Ok(())
}

/// Full path, because another `tar` on PATH (Git's) cannot read zip files.
fn system(name: &str) -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Command::new(PathBuf::from(root).join("System32").join(name))
}

/// Shows a folder in File Explorer.
pub fn open_folder(folder: &Path) {
    use std::os::windows::process::CommandExt;
    let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    // Always quoted, because Explorer splits an unquoted path at a comma. A path can't contain quotes.
    let _ = Command::new(windows.join("explorer.exe")).raw_arg(format!("\"{}\"", folder.display())).spawn();
}
