use crate::config::{downloads_dir, thumbs_dir};
use serde::Deserialize;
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

#[derive(Deserialize)]
struct ArchiveSearchResp {
    response: ArchiveDocs,
}

#[derive(Deserialize)]
struct ArchiveDocs {
    docs: Vec<ArchiveDoc>,
}

#[derive(Deserialize)]
struct ArchiveDoc {
    identifier: String,
    title: Option<String>,
}

#[derive(Deserialize)]
struct ArchiveFilesResp {
    result: Option<Vec<ArchiveFile>>,
}

#[derive(Deserialize)]
struct ArchiveFile {
    name: String,
    format: Option<String>,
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

pub fn search_online(query: &str) -> Result<Vec<OnlineWallpaper>, String> {
    let q = if query.trim().is_empty() {
        "abstract loop animation"
    } else {
        query.trim()
    };
    let encoded = q.replace(' ', "+");
    let url = format!(
        "https://archive.org/advancedsearch.php?q=mediatype:movies+AND+({encoded})&fl[]=identifier,title&rows=12&output=json"
    );

    let resp: ArchiveSearchResp = ureq::get(&url)
        .set("User-Agent", "LiveWall-Win11/0.2")
        .call()
        .map_err(|e| format!("Network error: {e}"))?
        .into_json()
        .map_err(|e| format!("JSON parse error: {e}"))?;

    let mut items = Vec::new();
    for doc in resp.response.docs.into_iter().take(8) {
        let meta_url = format!("https://archive.org/metadata/{}/files", doc.identifier);
        if let Ok(r) = ureq::get(&meta_url).set("User-Agent", "LiveWall-Win11/0.2").call() {
            if let Ok(files) = r.into_json::<ArchiveFilesResp>() {
                if let Some(list) = files.result {
                    if let Some(mp4) = list.into_iter().find(|f| {
                        f.name.to_lowercase().ends_with(".mp4")
                            || f.format.as_deref() == Some("MPEG4")
                    }) {
                        let dl = format!(
                            "https://archive.org/download/{}/{}",
                            doc.identifier, mp4.name
                        );
                        let thumb = format!("https://archive.org/services/img/{}", doc.identifier);
                        items.push(OnlineWallpaper {
                            id: doc.identifier.clone(),
                            title: doc.title.unwrap_or_else(|| doc.identifier.clone()),
                            category: "Archive".to_string(),
                            thumb_url: thumb,
                            mp4_url: dl,
                        });
                    }
                }
            }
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
            .set("User-Agent", "LiveWall-Win11/0.2")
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
        .set("User-Agent", "LiveWall-Win11/0.2")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let mut reader = resp.into_reader();
    let mut file = File::create(&dest).map_err(|e| format!("File create failed: {e}"))?;
    io::copy(&mut reader, &mut file).map_err(|e| format!("Write failed: {e}"))?;
    Ok(dest)
}
