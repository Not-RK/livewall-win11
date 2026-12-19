use crate::config::{app_data_dir, downloads_dir, find_tool};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const IDLE_PRIORITY_CLASS: u32 = 0x00000040;
pub const MAX_DIRECT_DURATION_SECS: f64 = 45.0;
pub const DEFAULT_LOOP_LEN_SECS: f64 = 25.0;

#[derive(Debug, Clone)]
pub struct YoutubeMeta {
    pub url: String,
    pub title: String,
    pub duration_secs: f64,
    pub suggested_start_secs: f64,
    pub has_heatmap: bool,
}

pub fn is_ytdlp_url(url: &str) -> bool {
    let low = url.trim().to_lowercase();
    if !(low.starts_with("http://") || low.starts_with("https://")) {
        return false;
    }
    let path_only = low.split('?').next().unwrap_or(&low);
    !matches!(
        path_only.rsplit('.').next(),
        Some("mp4" | "mkv" | "webm" | "mov" | "gif" | "m4v" | "avi" | "wmv")
    )
}

fn tools_dir() -> PathBuf {
    let dir = app_data_dir().join("tools");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn find_ytdlp() -> Option<String> {
    let local = tools_dir().join("yt-dlp.exe");
    if local.exists() {
        return Some(local.to_string_lossy().into_owned());
    }
    let resolved = find_tool("yt-dlp");
    if resolved != "yt-dlp" && Path::new(&resolved).exists() {
        return Some(resolved);
    }
    if Command::new("yt-dlp")
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some("yt-dlp".to_string());
    }
    None
}

pub fn update_ytdlp() -> Result<String, String> {
    let dest = tools_dir().join("yt-dlp.exe");
    let tmp = tools_dir().join("yt-dlp.tmp.exe");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent("DeskPresent/0.7")
        .build();

    let resp = agent
        .get("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe")
        .call()
        .map_err(|e| format!("Failed to download yt-dlp.exe: {e}"))?;

    let mut reader = resp.into_reader();
    let mut file = File::create(&tmp).map_err(|e| format!("yt-dlp file error: {e}"))?;
    io::copy(&mut reader, &mut file).map_err(|e| format!("yt-dlp write error: {e}"))?;
    let _ = file.flush();
    drop(file);
    let _ = fs::remove_file(&dest);
    fs::rename(&tmp, &dest).map_err(|e| format!("yt-dlp rename error: {e}"))?;

    let ver = Command::new(&dest)
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "latest".to_string());
    Ok(ver)
}

pub fn ensure_ytdlp() -> Result<String, String> {
    if let Some(p) = find_ytdlp() {
        return Ok(p);
    }
    let _ = update_ytdlp()?;
    Ok(tools_dir().join("yt-dlp.exe").to_string_lossy().into_owned())
}

pub fn fetch_youtube_info(url: &str, cookies_browser: &str) -> Result<YoutubeMeta, String> {
    let ytdlp = ensure_ytdlp()?;
    let mut args = vec![
        "--dump-single-json".to_string(),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
        "--skip-download".to_string(),
    ];
    if !cookies_browser.trim().is_empty() {
        args.push("--cookies-from-browser".to_string());
        args.push(cookies_browser.trim().to_string());
    }
    args.push(url.trim().to_string());
    let output = Command::new(&ytdlp)
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("yt-dlp launch failed: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let msg = err.lines().last().unwrap_or("Unknown yt-dlp error").trim();
        return Err(format!("YouTube metadata failed: {msg}"));
    }

    let v: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid YouTube JSON: {e}"))?;

    if v.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Err("Live streams cannot be used as a looping wallpaper.".to_string());
    }

    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .unwrap_or("YouTube Wallpaper")
        .to_string();
    let duration_secs = v.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0);

    let (suggested_start_secs, has_heatmap) = pick_best_start(&v, duration_secs);

    Ok(YoutubeMeta {
        url: url.trim().to_string(),
        title,
        duration_secs,
        suggested_start_secs,
        has_heatmap,
    })
}

fn pick_best_start(v: &Value, duration: f64) -> (f64, bool) {
    if duration <= DEFAULT_LOOP_LEN_SECS {
        return (0.0, false);
    }
    let max_start = (duration - DEFAULT_LOOP_LEN_SECS).max(0.0);
    if let Some(arr) = v.get("heatmap").and_then(|x| x.as_array()) {
        let mut best_val = -1.0_f64;
        let mut best_start = 0.0_f64;
        for entry in arr {
            let val = entry.get("value").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let st = entry.get("start_time").and_then(|x| x.as_f64()).unwrap_or(0.0);
            if val > best_val && st <= max_start {
                best_val = val;
                best_start = st;
            }
        }
        if best_val >= 0.0 {
            return (best_start.clamp(0.0, max_start), true);
        }
    }
    ((duration * 0.25).clamp(0.0, max_start), false)
}

pub fn download_youtube_segment(
    url: &str,
    title: &str,
    trim_range: Option<(f64, f64)>,
    compress: bool,
    cookies_browser: &str,
) -> Result<String, String> {
    let ytdlp = ensure_ytdlp()?;
    let safe: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(44)
        .collect();
    let base = if safe.is_empty() {
        "youtube_wall".to_string()
    } else {
        safe
    };
    let final_path = downloads_dir().join(format!("{base}.mp4"));
    let raw_tmp = downloads_dir().join(format!("{base}.yt_raw.mp4"));
    let _ = fs::remove_file(&raw_tmp);

    let raw_str = raw_tmp.to_string_lossy().into_owned();
    let mut args: Vec<String> = vec![
        "--no-playlist".into(),
        "--no-warnings".into(),
        "-f".into(),
        "bv*[height<=1080][ext=mp4]/b[height<=1080][ext=mp4]/bv*[height<=1080]/b[height<=1080]/b".into(),
        "--merge-output-format".into(),
        "mp4".into(),
        "-o".into(),
        raw_str.clone(),
    ];
    if !cookies_browser.trim().is_empty() {
        args.push("--cookies-from-browser".into());
        args.push(cookies_browser.trim().to_string());
    }

    let ffmpeg_bin = find_tool("ffmpeg");
    if let Some(parent) = Path::new(&ffmpeg_bin).parent() {
        if !parent.as_os_str().is_empty() {
            args.push("--ffmpeg-location".into());
            args.push(parent.to_string_lossy().into_owned());
        }
    }

    if let Some((start, end)) = trim_range {
        args.push("--download-sections".into());
        args.push(format!("*{start:.1}-{end:.1}"));
        args.push("--force-keyframes-at-cuts".into());
    }
    args.push(url.trim().to_string());

    let out = Command::new(&ytdlp)
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("yt-dlp run failed: {e}"))?;

    if !out.status.success() || !raw_tmp.exists() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().last().unwrap_or("Download failed").trim();
        let _ = fs::remove_file(&raw_tmp);
        return Err(format!("YouTube download failed: {msg}"));
    }

    if compress {
        let comp_tmp = downloads_dir().join(format!("{base}.yt_opt.mp4"));
        let comp_str = comp_tmp.to_string_lossy().into_owned();
        let status = Command::new(&ffmpeg_bin)
            .args([
                "-y",
                "-threads",
                "2",
                "-i",
                &raw_str,
                "-vf",
                "scale=-2:'min(ih,1080)',fps=30",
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
                &comp_str,
            ])
            .creation_flags(CREATE_NO_WINDOW | IDLE_PRIORITY_CLASS)
            .status();

        let _ = fs::remove_file(&raw_tmp);
        if matches!(status, Ok(s) if s.success()) && comp_tmp.exists() {
            let _ = fs::remove_file(&final_path);
            fs::rename(&comp_tmp, &final_path).map_err(|e| format!("Save failed: {e}"))?;
            return Ok(final_path.to_string_lossy().into_owned());
        }
        let _ = fs::remove_file(&comp_tmp);
        return Err("FFmpeg optimization failed.".to_string());
    }

    let _ = fs::remove_file(&final_path);
    fs::rename(&raw_tmp, &final_path).map_err(|e| format!("Save failed: {e}"))?;
    Ok(final_path.to_string_lossy().into_owned())
}

pub fn resolve_stream_url(
    url: &str,
    with_audio: bool,
    cookies_browser: &str,
) -> Result<String, String> {
    let ytdlp = ensure_ytdlp()?;
    let fmt = if with_audio {
        "b[height<=1080][ext=mp4][acodec!=none][vcodec!=none]/b[ext=mp4][acodec!=none]/b[acodec!=none]/b"
    } else {
        "bv*[height<=1080][ext=mp4]/b[height<=1080][ext=mp4]/bv*[height<=1080]/b[height<=1080]/b"
    };
    let mut args = vec![
        "-f".to_string(),
        fmt.to_string(),
        "-g".to_string(),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
    ];
    if !cookies_browser.trim().is_empty() {
        args.push("--cookies-from-browser".to_string());
        args.push(cookies_browser.trim().to_string());
    }
    args.push(url.trim().to_string());
    let out = Command::new(&ytdlp)
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("yt-dlp stream failed: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().last().unwrap_or("Stream resolve failed").trim();
        return Err(format!("YouTube stream failed: {msg}"));
    }

    let resolved = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if resolved.starts_with("http") {
        Ok(resolved)
    } else {
        Err("Could not extract playable YouTube stream URL.".to_string())
    }
}
