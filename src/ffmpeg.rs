use crate::config::{cache_dir, find_tool};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Checks video height with ffprobe. If > 1080p, transcodes to 1080p H.264 (yuv420p, no audio)
/// in %AppData%\LiveWall\cache\ for smooth iGPU playback, and returns the cached path.
pub fn prepare_video_for_igpu(input_path: &str, smart_downscale: bool) -> String {
    if !smart_downscale {
        return input_path.to_string();
    }

    let height = probe_video_height(input_path).unwrap_or(0);
    if height <= 1080 {
        return input_path.to_string();
    }

    let mut hasher = DefaultHasher::new();
    input_path.hash(&mut hasher);
    if let Ok(meta) = std::fs::metadata(input_path) {
        meta.len().hash(&mut hasher);
    }
    let cache_file = cache_dir().join(format!("{:x}_1080p.mp4", hasher.finish()));
    if cache_file.exists() {
        return cache_file.to_string_lossy().into_owned();
    }

    let ffmpeg_bin = find_tool("ffmpeg");
    let out_str = cache_file.to_string_lossy().into_owned();

    let status = Command::new(&ffmpeg_bin)
        .args([
            "-y",
            "-i",
            input_path,
            "-vf",
            "scale=-2:1080",
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-an",
            "-movflags",
            "+faststart",
            &out_str,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    if matches!(status, Ok(s) if s.success()) && Path::new(&out_str).exists() {
        out_str
    } else {
        input_path.to_string()
    }
}

fn probe_video_height(input_path: &str) -> Option<u32> {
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
        .creation_flags(CREATE_NO_WINDOW)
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
