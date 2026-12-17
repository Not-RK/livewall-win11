use crate::config::{downloads_dir, thumbs_dir};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

const CDN_STORE_URL: &str =
    "https://cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/store/store.json";
const EMBEDDED_STORE_JSON: &str = include_str!("../store/store.json");

static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn agent() -> &'static ureq::Agent {
    HTTP_AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout_read(Duration::from_secs(15))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) LiveWall/0.3")
            .build()
    })
}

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

pub fn load_embedded_store() -> Vec<OnlineWallpaper> {
    serde_json::from_str::<Vec<OnlineWallpaper>>(EMBEDDED_STORE_JSON).unwrap_or_default()
}

pub fn fetch_curated_store() -> Result<Vec<OnlineWallpaper>, String> {
    if let Ok(resp) = agent().get(CDN_STORE_URL).call() {
        if let Ok(items) = resp.into_json::<Vec<OnlineWallpaper>>() {
            return Ok(items);
        }
    }
    Ok(load_embedded_store())
}

/// Fetches live wallpapers with real preview thumbnails and 1080p MP4 links from MotionBGs.
pub fn fetch_motionbgs_page(query: &str, page: u32) -> Result<Vec<OnlineWallpaper>, String> {
    let q = query.trim();
    let url = if q.is_empty() {
        if page <= 1 {
            "https://motionbgs.com/".to_string()
        } else {
            format!("https://motionbgs.com/page/{page}/")
        }
    } else if page <= 1 {
        format!("https://motionbgs.com/search?q={}", q.replace(' ', "+"))
    } else {
        format!("https://motionbgs.com/search?q={}&page={page}", q.replace(' ', "+"))
    };

    let html = agent()
        .get(&url)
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
        let rel = &part[..end];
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
    thumbs_dir().join(format!("online_{safe}.jpg"))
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
        if let Ok(resp) = agent().get(&thumb_url).call() {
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

    let resp = match agent().get(url).call() {
        Ok(r) => r,
        Err(e) => {
            if let Some(rest) = url.strip_prefix("https://cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/") {
                let fallback = format!("https://github.com/Not-RK/livewall-win11/raw/main/{rest}");
                agent()
                    .get(&fallback)
                    .call()
                    .map_err(|e2| format!("Download failed: {e2}"))?
            } else {
                return Err(format!("Download failed: {e}"));
            }
        }
    };

    let mut reader = resp.into_reader();
    let mut file = File::create(&dest).map_err(|e| format!("File create failed: {e}"))?;
    io::copy(&mut reader, &mut file).map_err(|e| format!("Write failed: {e}"))?;
    Ok(dest)
}
