use crate::config::{downloads_dir, thumbs_dir};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::PathBuf;

const CURATED_STORE_URL: &str =
    "https://raw.githubusercontent.com/Not-RK/livewall-win11/main/store/store.json";

#[derive(Debug, Clone, Deserialize)]
pub struct OnlineWallpaper {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub thumb_url: String,
    #[serde(alias = "video_url")]
    pub mp4_url: String,
}

pub fn fetch_curated_store() -> Result<Vec<OnlineWallpaper>, String> {
    let items: Vec<OnlineWallpaper> = ureq::get(CURATED_STORE_URL)
        .set("User-Agent", "LiveWall-Win11/0.2")
        .call()
        .map_err(|e| format!("Store fetch error: {e}"))?
        .into_json()
        .map_err(|e| format!("Store JSON error: {e}"))?;
    Ok(items)
}

/// Fetches live wallpapers with real preview thumbnails and 1080p MP4 links from MotionBGs.
pub fn fetch_motionbgs(query: &str) -> Result<Vec<OnlineWallpaper>, String> {
    let q = query.trim();
    let url = if q.is_empty() {
        "https://motionbgs.com/".to_string()
    } else {
        format!("https://motionbgs.com/search?q={}", q.replace(' ', "+"))
    };

    let html = ureq::get(&url)
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .call()
        .map_err(|e| format!("MotionBGs error: {e}"))?
        .into_string()
        .map_err(|e| format!("Read error: {e}"))?;

    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let marker = "/i/c/364x205/media/";

    for part in html.split(marker).skip(1) {
        let Some(end) = part.find(".jpg") else {
            continue;
        };
        let rel = &part[..end]; // e.g. "10536/marin-dark-elegance.3840x2160"
        let Some((id_str, rest)) = rel.split_once('/') else {
            continue;
        };
        if !seen.insert(id_str.to_string()) {
            continue;
        }
        let slug = rest.split('.').next().unwrap_or(rest);
        let title = slug
            .split('-')
            .map(|w| {
                let mut ch = w.chars();
                match ch.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        let thumb_url = format!("https://motionbgs.com{marker}{rel}.jpg");
        let mp4_url = format!("https://motionbgs.com/media/{id_str}/{slug}.1920x1080.mp4");

        items.push(OnlineWallpaper {
            id: format!("mbg_{id_str}"),
            title,
            category: "MotionBGs · 1080p".to_string(),
            thumb_url,
            mp4_url,
        });

        if items.len() >= 18 {
            break;
        }
    }

    Ok(items)
}

pub fn get_online_thumb_path(id: &str) -> PathBuf {
    let safe: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    thumbs_dir().join(format!("online_{safe}.img"))
}

pub fn ensure_online_thumb_async(id: String, thumb_url: String) {
    if thumb_url.is_empty() {
        return;
    }
    let dest = get_online_thumb_path(&id);
    if dest.exists() {
        return;
    }
    std::thread::spawn(move || {
        if let Ok(resp) = ureq::get(&thumb_url)
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call()
        {
            let tmp = dest.with_extension("tmp");
            if let Ok(mut file) = File::create(&tmp) {
                let mut reader = resp.into_reader();
                if io::copy(&mut reader, &mut file).is_ok() {
                    let _ = std::fs::rename(&tmp, &dest);
                } else {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
    });
}

pub fn download_video(url: &str, name_hint: &str) -> Result<PathBuf, String> {
    let safe: String = name_hint
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    let filename = if safe.is_empty() {
        "online_wallpaper.mp4".to_string()
    } else {
        format!("{safe}.mp4")
    };
    let dest = downloads_dir().join(filename);

    let resp = ureq::get(url)
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let mut reader = resp.into_reader();
    let mut file = File::create(&dest).map_err(|e| format!("File create failed: {e}"))?;
    io::copy(&mut reader, &mut file).map_err(|e| format!("Write failed: {e}"))?;
    Ok(dest)
}
