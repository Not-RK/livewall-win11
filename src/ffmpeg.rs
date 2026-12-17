use crate::config::{cache_dir, find_tool, thumbs_dir};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const IDLE_PRIORITY_CLASS: u32 = 0x00000040;
pub const WM_CACHE_READY: u32 = 0x8000 + 2;

static TRANSCODE_LOCK: Mutex<()> = Mutex::new(());
static THUMB_QUEUE: OnceLock<mpsc::Sender<String>> = OnceLock::new();

pub fn get_cached_path(input_path: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    input_path.hash(&mut hasher);
    if let Ok(meta) = fs::metadata(input_path) {
        meta.len().hash(&mut hasher);
    }
    cache_dir().join(format!("{:x}_1080p.mp4", hasher.finish()))
}

pub fn get_thumb_path(input_path: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    input_path.hash(&mut hasher);
    if let Ok(meta) = fs::metadata(input_path) {
        meta.len().hash(&mut hasher);
    }
    thumbs_dir().join(format!("{:x}.jpg", hasher.finish()))
}

/// Queues thumbnail generation on a single IDLE-priority worker so multiple videos never spike CPU.
pub fn ensure_thumbnail_async(input_path: String) {
    let thumb = get_thumb_path(&input_path);
    if thumb.exists() || !Path::new(&input_path).exists() {
        return;
    }

    let tx = THUMB_QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for path in rx {
                let thumb = get_thumb_path(&path);
                if thumb.exists() || !Path::new(&path).exists() {
                    continue;
                }
                let ffmpeg_bin = find_tool("ffmpeg");
                let tmp = thumb.with_extension("tmp.jpg");
                let tmp_str = tmp.to_string_lossy().into_owned();
                let status = Command::new(&ffmpeg_bin)
                    .args([
                        "-y",
                        "-threads",
                        "2",
                        "-ss",
                        "00:00:01",
                        "-i",
                        &path,
                        "-vframes",
                        "1",
                        "-vf",
                        "scale=240:135:force_original_aspect_ratio=increase,crop=240:135",
                        "-q:v",
                        "5",
                        &tmp_str,
                    ])
                    .creation_flags(CREATE_NO_WINDOW | IDLE_PRIORITY_CLASS)
                    .status();
                if matches!(status, Ok(s) if s.success()) && tmp.exists() {
                    let _ = fs::rename(&tmp, &thumb);
                } else {
                    let _ = fs::remove_file(&tmp);
                }
            }
        });
        tx
    });

    let _ = tx.send(input_path);
}

/// Spawns an IDLE-priority, 2-thread background transcode (one at a time) for >1080p videos.
pub fn prepare_video_async(input_path: String, tray_hwnd_raw: isize) {
    std::thread::spawn(move || {
        let _guard = TRANSCODE_LOCK.lock().ok();
        let cache_file = get_cached_path(&input_path);
        if cache_file.exists() {
            return;
        }

        let height = probe_video_height(&input_path).unwrap_or(0);
        if height <= 1080 {
            return;
        }

        let ffmpeg_bin = find_tool("ffmpeg");
        let tmp_file = cache_file.with_extension("tmp.mp4");
        let tmp_str = tmp_file.to_string_lossy().into_owned();

        let status = Command::new(&ffmpeg_bin)
            .args([
                "-y",
                "-threads",
                "2",
                "-i",
                &input_path,
                "-vf",
                "scale=-2:1080",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "21",
                "-pix_fmt",
                "yuv420p",
                "-an",
                "-movflags",
                "+faststart",
                &tmp_str,
            ])
            .creation_flags(CREATE_NO_WINDOW | IDLE_PRIORITY_CLASS)
            .status();

        if matches!(status, Ok(s) if s.success()) && tmp_file.exists() {
            if fs::rename(&tmp_file, &cache_file).is_ok() {
                let boxed = Box::new(input_path);
                let ptr = Box::into_raw(boxed) as isize;
                unsafe {
                    let _ = PostMessageW(
                        HWND(tray_hwnd_raw as *mut core::ffi::c_void),
                        WM_CACHE_READY,
                        WPARAM(0),
                        LPARAM(ptr),
                    );
                }
            }
        } else {
            let _ = fs::remove_file(&tmp_file);
        }
    });
}

pub fn clear_cache() -> usize {
    let dir = cache_dir();
    let mut removed = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.path().is_file() && fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

fn probe_video_height(input_path: &str) -> Option<u32> {
    if !Path::new(input_path).exists() {
        return None;
    }
    let ffprobe_bin = find_tool("ffprobe");
    let output = Command::new(&ffprobe_bin)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=height",
            "-of",
            "csv=p=0",
            input_path,
        ])
        .creation_flags(CREATE_NO_WINDOW | IDLE_PRIORITY_CLASS)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .ok()
}
