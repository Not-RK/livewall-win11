use crate::config::downloads_dir;
use serde::Deserialize;
use std::fs::File;
use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct OnlineWallpaper {
    pub id: String,
    pub title: String,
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

/// Fetches public looping MP4 wallpapers from Internet Archive's open JSON API.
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
                        items.push(OnlineWallpaper {
                            id: doc.identifier.clone(),
                            title: doc.title.unwrap_or_else(|| doc.identifier.clone()),
                            mp4_url: dl,
                        });
                    }
                }
            }
        }
    }
    Ok(items)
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
