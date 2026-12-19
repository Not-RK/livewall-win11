use crate::config::{downloads_dir, thumbs_dir};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;

pub enum DownloadEvent {
    Progress { downloaded: u64, total: Option<u64> },
    Done(Result<String, String>),
}

const CDN_STORE_URL: &str =
    "https://cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/store/store.json";
const EMBEDDED_STORE_JSON: &str = include_str!("../store/store.json");

static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn agent() -> &'static ureq::Agent {
    HTTP_AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout_read(Duration::from_secs(15))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) DeskPresent/0.7")
            .build()
    })
}

#[derive(Debug, Clone)]
pub struct QualityVariant {
    pub label: String,
    pub url: String,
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
    #[serde(skip)]
    pub variants: Vec<QualityVariant>,
}

fn normalize_repo_url(url: &str) -> String {
    for prefix in [
        "https://github.com/Not-RK/livewall-win11/releases/download/wallpapers-v1/",
        "https://github.com/Not-RK/livewall-win11/raw/main/assets/wallpapers/",
    ] {
        if let Some(file) = url.strip_prefix(prefix) {
            return format!("https://cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/assets/wallpapers/{file}");
        }
    }
    url.to_string()
}

pub fn load_embedded_store() -> Vec<OnlineWallpaper> {
    let s = EMBEDDED_STORE_JSON.trim_start_matches('\u{feff}');
    serde_json::from_str::<Vec<OnlineWallpaper>>(s).unwrap_or_default()
}

pub fn fetch_curated_store() -> Result<Vec<OnlineWallpaper>, String> {
    if let Ok(resp) = agent().get(CDN_STORE_URL).call() {
        if let Ok(text) = resp.into_string() {
            let s = text.trim_start_matches('\u{feff}');
            if let Ok(mut items) = serde_json::from_str::<Vec<OnlineWallpaper>>(s) {
                if !items.is_empty() {
                    for it in &mut items {
                        it.mp4_url = normalize_repo_url(&it.mp4_url);
                    }
                    return Ok(items);
                }
            }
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
            format!("https://motionbgs.com/{page}/")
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
        let mp4_4k = format!("https://motionbgs.com/media/{id_str}/{slug}.3840x2160.mp4");

        items.push(OnlineWallpaper {
            id: format!("mbg_{id_str}"),
            title,
            category: "MotionBGs".to_string(),
            thumb_url,
            mp4_url: mp4_url.clone(),
            variants: vec![
                QualityVariant { label: "1080p".to_string(), url: mp4_url },
                QualityVariant { label: "4K".to_string(), url: mp4_4k },
            ],
        });

        if items.len() >= 30 {
            break;
        }
    }

    Ok(items)
}

/// Fetches live wallpapers (.mp4 + .webp/.jpg thumbs) from WallpaperWaves.
pub fn fetch_wallpaperwaves_page(query: &str, page: u32) -> Result<Vec<OnlineWallpaper>, String> {
    let q = query.trim();
    let url = if q.is_empty() {
        if page <= 1 {
            "https://wallpaperwaves.com/".to_string()
        } else {
            format!("https://wallpaperwaves.com/page/{page}/")
        }
    } else if page <= 1 {
        format!("https://wallpaperwaves.com/?s={}", q.replace(' ', "+"))
    } else {
        format!("https://wallpaperwaves.com/page/{page}/?s={}", q.replace(' ', "+"))
    };

    let mut items = Vec::new();
    let mut seen = HashSet::new();

    let html_res: Result<String, String> = agent()
        .get(&url)
        .call()
        .map_err(|e| format!("WallpaperWaves error: {e}"))
        .and_then(|r| r.into_string().map_err(|e| format!("Read error: {e}")));

    match html_res {
        Ok(html) => {
            parse_wallpaperwaves_html(&html, "", &mut seen, &mut items, 24);
            Ok(items)
        }
        Err(first_err) if !q.is_empty() && page <= 1 => {
            let q_low = q.to_lowercase();
            let pages: Vec<String> = std::thread::scope(|s| {
                let handles: Vec<_> = [
                    "https://wallpaperwaves.com/",
                    "https://wallpaperwaves.com/page/2/",
                    "https://wallpaperwaves.com/page/3/",
                ]
                .iter()
                .map(|u| s.spawn(move || agent().get(u).call().ok().and_then(|r| r.into_string().ok())))
                .collect();
                handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
            });
            if pages.is_empty() {
                return Err(format!("WallpaperWaves error: {first_err}"));
            }
            for html in &pages {
                parse_wallpaperwaves_html(html, &q_low, &mut seen, &mut items, 24);
            }
            Ok(items)
        }
        Err(e) => Err(format!("WallpaperWaves error: {e}")),
    }
}

fn slug_to_title(slug: &str) -> String {
    slug.split('-')
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(c) => format!("{}{}", c.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn matches_query(slug: &str, title: &str, q_low: &str) -> bool {
    if q_low.is_empty() {
        return true;
    }
    let slug_low = slug.to_lowercase();
    let title_low = title.to_lowercase();
    q_low
        .split_whitespace()
        .all(|w| slug_low.contains(w) || title_low.contains(w))
}

fn parse_wallpaperwaves_html(
    html: &str,
    q_low: &str,
    seen: &mut HashSet<String>,
    items: &mut Vec<OnlineWallpaper>,
    limit: usize,
) {
    let marker = "https://wallpaperwaves.com/wp-content/uploads/";
    for part in html.split(marker).skip(1) {
        let Some(end) = part.find("-preview.mp4") else {
            continue;
        };
        let rel = &part[..end];
        if rel.contains('"') || rel.contains('<') || rel.len() > 140 {
            continue;
        }
        let slug = rel.rsplit('/').next().unwrap_or(rel);
        let title = slug_to_title(slug);
        if !matches_query(slug, &title, q_low) || !seen.insert(slug.to_string()) {
            continue;
        }
        let mp4_url = format!("{marker}{rel}-preview.mp4");
        let thumb_url = format!("{marker}{rel}-wallpaperwaves-com-768x432.webp");
        items.push(OnlineWallpaper {
            id: format!("ww_{slug}"),
            title,
            category: "WallpaperWaves".to_string(),
            thumb_url,
            mp4_url,
            variants: Vec::new(),
        });
        if items.len() >= limit {
            break;
        }
    }
}

fn parse_livelyapp_html(
    html: &str,
    q_low: &str,
    seen: &mut HashSet<String>,
    items: &mut Vec<OnlineWallpaper>,
    limit: usize,
) {
    let marker = "https://cdn.livelywallpaper.app/wallpapers/";
    for part in html.split(marker).skip(1) {
        let Some(end) = part.find("/preview.mp4") else {
            continue;
        };
        let slug = &part[..end];
        if slug.contains('"') || slug.contains('/') || slug.len() > 100 {
            continue;
        }
        let title = slug_to_title(slug);
        if !matches_query(slug, &title, q_low) || !seen.insert(slug.to_string()) {
            continue;
        }
        let mp4_url = format!("{marker}{slug}/download.mp4");
        let hd_url = format!("{marker}{slug}/hd.mp4");
        let thumb_url =
            format!("https://cdn.livelywallpaper.app/images/wallpapers/library/{slug}-640.webp");
        items.push(OnlineWallpaper {
            id: format!("lv_{slug}"),
            title,
            category: "LivelyApp".to_string(),
            thumb_url,
            mp4_url: mp4_url.clone(),
            variants: vec![
                QualityVariant { label: "4K/Full".to_string(), url: mp4_url },
                QualityVariant { label: "HD".to_string(), url: hd_url },
            ],
        });
        if items.len() >= limit {
            break;
        }
    }
}

/// Fetches live wallpapers (.mp4 + .webp thumbs) from LivelyWallpaper.app.
/// When a search query is given on page 1, scans all category pages concurrently.
pub fn fetch_livelyapp_page(query: &str, page: u32) -> Result<Vec<OnlineWallpaper>, String> {
    let q_low = query.trim().to_lowercase();
    let cats = [
        "",
        "anime/",
        "cars/",
        "space/",
        "art-fantasy/",
        "games/",
        "nature/",
        "4k/",
    ];

    let mut items = Vec::new();
    let mut seen = HashSet::new();

    if !q_low.is_empty() && page <= 1 {
        let pages: Vec<String> = std::thread::scope(|s| {
            let handles: Vec<_> = cats
                .iter()
                .map(|c| {
                    let url = format!("https://livelywallpaper.app/live-wallpapers/{c}");
                    s.spawn(move || agent().get(&url).call().ok().and_then(|r| r.into_string().ok()))
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
        });
        if pages.is_empty() {
            return Err("LivelyApp search failed: network unreachable".to_string());
        }
        for html in &pages {
            parse_livelyapp_html(html, &q_low, &mut seen, &mut items, 36);
            if items.len() >= 36 {
                break;
            }
        }
        return Ok(items);
    }

    let idx = (page.saturating_sub(1) as usize).min(cats.len() - 1);
    let url = format!("https://livelywallpaper.app/live-wallpapers/{}", cats[idx]);
    let html = agent()
        .get(&url)
        .call()
        .map_err(|e| format!("LivelyApp error: {e}"))?
        .into_string()
        .map_err(|e| format!("Read error: {e}"))?;

    parse_livelyapp_html(&html, &q_low, &mut seen, &mut items, 24);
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

pub fn download_video_with_progress(
    url: String,
    name_hint: String,
    tx: mpsc::Sender<DownloadEvent>,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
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
        let tmp = dest.with_extension("tmp.mp4");

        let resp = match agent().get(&url).call() {
            Ok(r) => r,
            Err(e) => {
                if let Some(rest) = url.strip_prefix("https://cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/") {
                    let fallback = format!("https://github.com/Not-RK/livewall-win11/raw/main/{rest}");
                    match agent().get(&fallback).call() {
                        Ok(r2) => r2,
                        Err(e2) => {
                            let _ = tx.send(DownloadEvent::Done(Err(format!("Download failed: {e2}"))));
                            return;
                        }
                    }
                } else if let Some(base) = url.strip_suffix("/download.mp4") {
                    let hd = format!("{base}/hd.mp4");
                    let prev = format!("{base}/preview.mp4");
                    match agent().get(&hd).call().or_else(|_| agent().get(&prev).call()) {
                        Ok(r2) => r2,
                        Err(e2) => {
                            let _ = tx.send(DownloadEvent::Done(Err(format!("Download failed: {e2}"))));
                            return;
                        }
                    }
                } else if let Some(base) = url.strip_suffix(".3840x2160.mp4") {
                    let hd = format!("{base}.1920x1080.mp4");
                    match agent().get(&hd).call() {
                        Ok(r2) => r2,
                        Err(e2) => {
                            let _ = tx.send(DownloadEvent::Done(Err(format!("Download failed: {e2}"))));
                            return;
                        }
                    }
                } else {
                    let _ = tx.send(DownloadEvent::Done(Err(format!("Download failed: {e}"))));
                    return;
                }
            }
        };

        let total = resp
            .header("Content-Length")
            .and_then(|v| v.parse::<u64>().ok());

        let mut reader = resp.into_reader();
        let mut file = match File::create(&tmp) {
            Ok(f) => f,
            Err(e) => {
                let _ = tx.send(DownloadEvent::Done(Err(format!("File create failed: {e}"))));
                return;
            }
        };

        let mut buf = [0u8; 65536];
        let mut downloaded: u64 = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                drop(file);
                let _ = std::fs::remove_file(&tmp);
                let _ = tx.send(DownloadEvent::Done(Err("Download cancelled".to_string())));
                return;
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = file.write_all(&buf[..n]) {
                        drop(file);
                        let _ = std::fs::remove_file(&tmp);
                        let _ = tx.send(DownloadEvent::Done(Err(format!("Write failed: {e}"))));
                        return;
                    }
                    downloaded += n as u64;
                    let _ = tx.send(DownloadEvent::Progress { downloaded, total });
                }
                Err(e) => {
                    drop(file);
                    let _ = std::fs::remove_file(&tmp);
                    let _ = tx.send(DownloadEvent::Done(Err(format!("Download error: {e}"))));
                    return;
                }
            }
        }

        drop(file);
        if std::fs::rename(&tmp, &dest).is_ok() {
            let _ = tx.send(DownloadEvent::Done(Ok(dest.to_string_lossy().into_owned())));
        } else {
            let _ = std::fs::remove_file(&tmp);
            let _ = tx.send(DownloadEvent::Done(Err("Failed to save file".to_string())));
        }
    });
}

pub fn probe_remote_size_async(url: String, tx: mpsc::Sender<(String, String)>) {
    if url.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        if let Ok(resp) = agent().head(&url).call() {
            if let Some(len_str) = resp.header("Content-Length") {
                if let Ok(bytes) = len_str.parse::<u64>() {
                    let mb = bytes as f64 / (1024.0 * 1024.0);
                    let _ = tx.send((url, format!("{mb:.1} MB")));
                }
            }
        }
    });
}
