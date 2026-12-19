use crate::config::{cache_dir, find_tool, thumbs_dir};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, OnceLock};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;
#[cfg(windows)]
const IDLE_PRIORITY_CLASS: u32 = 0x00000040;
pub const WM_CACHE_READY: u32 = 0x8000 + 2;

#[cfg(windows)]
fn bg_cmd(cmd: &mut Command) -> &mut Command {
    cmd.creation_flags(CREATE_NO_WINDOW | IDLE_PRIORITY_CLASS)
}

#[cfg(not(windows))]
fn bg_cmd(cmd: &mut Command) -> &mut Command {
    cmd
}

static THUMB_QUEUE: OnceLock<mpsc::Sender<(String, PathBuf)>> = OnceLock::new();

pub enum CompressEvent {
    Progress(f32),
    Done(Result<String, String>),
}

#[derive(Clone)]
pub struct VideoStats {
    pub height: u32,
    pub size_mb: f64,
    pub bitrate_mbps: f64,
}

pub fn probe_video_stats(input_path: &str) -> Option<VideoStats> {
    let meta = fs::metadata(input_path).ok()?;
    let size_mb = meta.len() as f64 / (1024.0 * 1024.0);
    let height = probe_video_height(input_path).unwrap_or(1080);
    let dur_secs = probe_duration_us(input_path).unwrap_or(0) as f64 / 1_000_000.0;
    let bitrate_mbps = if dur_secs > 0.1 {
        (meta.len() as f64 * 8.0) / (dur_secs * 1_000_000.0)
    } else {
        0.0
    };
    Some(VideoStats {
        height,
        size_mb,
        bitrate_mbps,
    })
}

pub fn needs_compression(s: &VideoStats) -> bool {
    s.height > 1080 || s.bitrate_mbps > 6.0 || s.size_mb > 20.0
}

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

pub fn ensure_thumbnail_async(input_path: String) {
    let thumb = get_thumb_path(&input_path);
    if thumb.exists() || !Path::new(&input_path).exists() {
        return;
    }
    enqueue_thumb_job(input_path, thumb);
}

pub fn ensure_remote_thumb_async(mp4_url: String, dest: PathBuf) {
    if dest.exists() || mp4_url.is_empty() {
        return;
    }
    enqueue_thumb_job(mp4_url, dest);
}

fn enqueue_thumb_job(source: String, dest: PathBuf) {
    let tx = THUMB_QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(String, PathBuf)>();
        std::thread::spawn(move || {
            for (src, thumb) in rx {
                if thumb.exists() {
                    continue;
                }
                if !src.starts_with("http") && !Path::new(&src).exists() {
                    continue;
                }
                let ffmpeg_bin = find_tool("ffmpeg");
                let tmp = thumb.with_extension("tmp.jpg");
                let tmp_str = tmp.to_string_lossy().into_owned();
                let mut cmd = Command::new(&ffmpeg_bin);
                cmd.args([
                        "-y",
                        "-threads",
                        "2",
                        "-ss",
                        "00:00:01",
                        "-i",
                        &src,
                        "-vframes",
                        "1",
                        "-update",
                        "1",
                        "-vf",
                        "scale=240:135:force_original_aspect_ratio=increase,crop=240:135",
                        "-q:v",
                        "5",
                        &tmp_str,
                    ]);
                let status = bg_cmd(&mut cmd).status();
                if matches!(status, Ok(s) if s.success()) && tmp.exists() {
                    let _ = fs::rename(&tmp, &thumb);
                } else {
                    let _ = fs::remove_file(&tmp);
                }
            }
        });
        tx
    });

    let _ = tx.send((source, dest));
}

/// Converts an animated .gif into a native Media Foundation-compatible .mp4 loop in cache.
pub fn convert_gif_to_mp4(gif_path: &str) -> Option<String> {
    let mut hasher = DefaultHasher::new();
    gif_path.hash(&mut hasher);
    if let Ok(meta) = fs::metadata(gif_path) {
        meta.len().hash(&mut hasher);
    }
    let out = cache_dir().join(format!("{:x}_gif.mp4", hasher.finish()));
    if out.exists() {
        return Some(out.to_string_lossy().into_owned());
    }

    let ffmpeg_bin = find_tool("ffmpeg");
    let tmp = out.with_extension("tmp.mp4");
    let tmp_str = tmp.to_string_lossy().into_owned();
    let mut cmd = Command::new(&ffmpeg_bin);
    cmd.args([
            "-y",
            "-threads",
            "2",
            "-i",
            gif_path,
            "-movflags",
            "+faststart",
            "-pix_fmt",
            "yuv420p",
            "-vf",
            "scale=trunc(iw/2)*2:trunc(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "19",
            "-an",
            &tmp_str,
        ]);
    let status = bg_cmd(&mut cmd).status();

    if matches!(status, Ok(s) if s.success()) && tmp.exists() && fs::rename(&tmp, &out).is_ok() {
        Some(out.to_string_lossy().into_owned())
    } else {
        let _ = fs::remove_file(&tmp);
        None
    }
}

pub fn probe_video_height(input_path: &str) -> Option<u32> {
    if !Path::new(input_path).exists() {
        return None;
    }
    let ffprobe_bin = find_tool("ffprobe");
    let mut cmd = Command::new(&ffprobe_bin);
    cmd.args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=height",
            "-of",
            "csv=p=0",
            input_path,
        ]);
    let output = bg_cmd(&mut cmd).output().ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .ok()
}

fn probe_video_fps(input_path: &str) -> Option<f64> {
    let ffprobe_bin = find_tool("ffprobe");
    let mut cmd = Command::new(&ffprobe_bin);
    cmd.args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=r_frame_rate",
            "-of",
            "csv=p=0",
            input_path,
        ]);
    let output = bg_cmd(&mut cmd).output().ok()?;
    let txt = String::from_utf8_lossy(&output.stdout);
    let txt = txt.trim();
    if let Some((num, den)) = txt.split_once('/') {
        let n: f64 = num.parse().ok()?;
        let d: f64 = den.parse().ok()?;
        if d > 0.0 {
            return Some(n / d);
        }
    }
    txt.parse::<f64>().ok()
}

fn probe_duration_us(input_path: &str) -> Option<u64> {
    let ffprobe_bin = find_tool("ffprobe");
    let mut cmd = Command::new(&ffprobe_bin);
    cmd.args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
            input_path,
        ]);
    let output = bg_cmd(&mut cmd).output().ok()?;

    let secs: f64 = String::from_utf8_lossy(&output.stdout).trim().parse().ok()?;
    if secs > 0.0 {
        Some((secs * 1_000_000.0) as u64)
    } else {
        None
    }
}

pub fn get_graded_path(input_path: &str, brightness: f32, contrast: f32, saturation: f32) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    input_path.hash(&mut hasher);
    format!("{brightness:.2}_{contrast:.2}_{saturation:.2}").hash(&mut hasher);
    if let Ok(meta) = fs::metadata(input_path) {
        meta.len().hash(&mut hasher);
    }
    cache_dir().join(format!("{:x}_grade.mp4", hasher.finish()))
}

pub fn apply_color_grade_with_progress(
    input_path: String,
    brightness: f32,
    contrast: f32,
    saturation: f32,
    tx: mpsc::Sender<CompressEvent>,
    cancel: Arc<AtomicBool>,
) {
    let out_file = get_graded_path(&input_path, brightness, contrast, saturation);
    let fps = probe_video_fps(&input_path).unwrap_or(30.0);
    let vf = if fps > 31.0 {
        format!(
            "scale=-2:'min(ih,1080)',fps=30,eq=brightness={:.2}:contrast={:.2}:saturation={:.2}",
            brightness.clamp(-0.5, 0.5),
            contrast.clamp(0.5, 2.0),
            saturation.clamp(0.0, 2.0)
        )
    } else {
        format!(
            "scale=-2:'min(ih,1080)',eq=brightness={:.2}:contrast={:.2}:saturation={:.2}",
            brightness.clamp(-0.5, 0.5),
            contrast.clamp(0.5, 2.0),
            saturation.clamp(0.0, 2.0)
        )
    };
    run_ffmpeg_with_progress(input_path, out_file, vf, tx, cancel);
}

pub fn compress_video_with_progress(
    input_path: String,
    tx: mpsc::Sender<CompressEvent>,
    cancel: Arc<AtomicBool>,
) {
    let cache_file = get_cached_path(&input_path);
    let fps = probe_video_fps(&input_path).unwrap_or(30.0);
    let vf = if fps > 31.0 {
        "scale=-2:'min(ih,1080)',fps=30".to_string()
    } else {
        "scale=-2:'min(ih,1080)'".to_string()
    };
    run_ffmpeg_with_progress(input_path, cache_file, vf, tx, cancel);
}

fn run_ffmpeg_with_progress(
    input_path: String,
    out_file: PathBuf,
    vf: String,
    tx: mpsc::Sender<CompressEvent>,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        if out_file.exists() {
            let _ = tx.send(CompressEvent::Done(Ok(
                out_file.to_string_lossy().into_owned(),
            )));
            return;
        }

        let total_us = probe_duration_us(&input_path).unwrap_or(0);
        let ffmpeg_bin = find_tool("ffmpeg");
        let tmp_file = out_file.with_extension("tmp.mp4");
        let tmp_str = tmp_file.to_string_lossy().into_owned();

        let mut cmd = Command::new(&ffmpeg_bin);
        cmd.args([
                "-y",
                "-threads",
                "2",
                "-i",
                &input_path,
                "-vf",
                &vf,
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "22",
                "-maxrate",
                "4M",
                "-bufsize",
                "8M",
                "-bf",
                "0",
                "-g",
                "30",
                "-pix_fmt",
                "yuv420p",
                "-an",
                "-movflags",
                "+faststart",
                "-progress",
                "pipe:1",
                "-nostats",
                &tmp_str,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = match bg_cmd(&mut cmd).spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(CompressEvent::Done(Err(format!("FFmpeg launch failed: {e}"))));
                return;
            }
        };

        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_file(&tmp_file);
                    let _ = tx.send(CompressEvent::Done(Err("Compression cancelled".to_string())));
                    return;
                }
                if let Some(val) = line.strip_prefix("out_time_us=") {
                    if total_us > 0 {
                        if let Ok(cur) = val.trim().parse::<u64>() {
                            let pct = (cur as f32 / total_us as f32).clamp(0.0, 0.99);
                            let _ = tx.send(CompressEvent::Progress(pct));
                        }
                    }
                }
            }
        }

        let status = child.wait();
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&tmp_file);
            let _ = tx.send(CompressEvent::Done(Err("Compression cancelled".to_string())));
            return;
        }

        if matches!(status, Ok(s) if s.success()) && tmp_file.exists() {
            if fs::rename(&tmp_file, &out_file).is_ok() {
                let _ = tx.send(CompressEvent::Progress(1.0));
                let _ = tx.send(CompressEvent::Done(Ok(
                    out_file.to_string_lossy().into_owned(),
                )));
                return;
            }
        }

        let _ = fs::remove_file(&tmp_file);
        let _ = tx.send(CompressEvent::Done(Err("FFmpeg compression failed".to_string())));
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
