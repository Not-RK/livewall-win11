use serde::Deserialize;
use std::fs::File;
use std::io;
use std::process::Command;
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_WEB: &str =
    "https://github.com/Not-RK/livewall-win11/releases/latest";
const RELEASES_LIST_API: &str =
    "https://api.github.com/repos/Not-RK/livewall-win11/releases?per_page=8";
#[cfg(windows)]
const UPDATE_ASSET_NAME: &str = "DeskPresent-Setup.exe";
#[cfg(not(windows))]
const UPDATE_ASSET_NAME: &str = "DeskPresent-Linux-x86_64.tar.gz";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub setup_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn parse_ver(s: &str) -> (u32, u32, u32) {
    let clean = s.trim().trim_start_matches('v').trim_start_matches('V');
    let mut parts = clean.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    // Primary: GitHub web /releases/latest 302 redirect (no API rate limit), verified by HEAD.
    let no_redir = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .user_agent("DeskPresent-Updater/0.8")
        .build();

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .user_agent("DeskPresent-Updater/0.8")
        .build();

    if let Ok(resp) = no_redir.get(LATEST_RELEASE_WEB).call() {
        if let Some(loc) = resp.header("Location") {
            if let Some(tag) = loc.trim_end_matches('/').rsplit('/').next() {
                if (tag.starts_with('v') || tag.starts_with('V'))
                    && parse_ver(tag) > parse_ver(CURRENT_VERSION)
                {
                    let candidate = format!(
                        "https://github.com/Not-RK/livewall-win11/releases/download/{tag}/{UPDATE_ASSET_NAME}"
                    );
                    if agent.head(&candidate).call().is_ok() {
                        return Ok(Some(UpdateInfo {
                            version: tag.to_string(),
                            setup_url: candidate,
                        }));
                    }
                }
            }
        }
    }

    // Fallback (and OS-specific --latest=false releases): scan recent releases for matching OS asset.
    let resp = match agent.get(RELEASES_LIST_API).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(format!("Update check failed: {e}")),
    };

    let releases: Vec<GhRelease> = resp
        .into_json()
        .map_err(|e| format!("Invalid release JSON: {e}"))?;

    let mut best: Option<(u32, u32, u32, UpdateInfo)> = None;
    for rel in releases {
        let ver = parse_ver(&rel.tag_name);
        if ver <= parse_ver(CURRENT_VERSION) {
            continue;
        }
        if let Some(asset) = rel
            .assets
            .into_iter()
            .find(|a| a.name.eq_ignore_ascii_case(UPDATE_ASSET_NAME))
        {
            if best.as_ref().map(|b| ver > (b.0, b.1, b.2)).unwrap_or(true) {
                best = Some((
                    ver.0,
                    ver.1,
                    ver.2,
                    UpdateInfo {
                        version: rel.tag_name,
                        setup_url: asset.browser_download_url,
                    },
                ));
            }
        }
    }
    Ok(best.map(|b| b.3))
}

pub fn download_and_install_update(setup_url: &str) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(60))
        .user_agent("DeskPresent-Updater/0.7")
        .build();

    let resp = agent
        .get(setup_url)
        .call()
        .map_err(|e| format!("Download update failed: {e}"))?;

    #[cfg(windows)]
    let dest = std::env::temp_dir().join("DeskPresent-Setup-Update.exe");
    #[cfg(not(windows))]
    let dest = crate::config::downloads_dir().join("DeskPresent-Linux-x86_64.tar.gz");
    let mut file = File::create(&dest).map_err(|e| format!("Create update file failed: {e}"))?;
    let mut reader = resp.into_reader();
    io::copy(&mut reader, &mut file).map_err(|e| format!("Write update failed: {e}"))?;
    drop(file);

    #[cfg(windows)]
    {
        Command::new(&dest)
            .arg("/SILENT")
            .spawn()
            .map_err(|e| format!("Launch installer failed: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        let stage = std::env::temp_dir().join("deskpresent_update");
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(&stage).map_err(|e| format!("Create stage dir failed: {e}"))?;
        let status = Command::new("tar")
            .args([
                "-xzf",
                &dest.to_string_lossy(),
                "-C",
                &stage.to_string_lossy(),
            ])
            .status()
            .map_err(|e| format!("Extract update failed: {e}"))?;
        if !status.success() {
            return Err("Failed to extract Linux update archive.".to_string());
        }
        let installer = stage.join("install.sh");
        if installer.exists() {
            Command::new("bash")
                .arg(&installer)
                .spawn()
                .map_err(|e| format!("Launch Linux installer failed: {e}"))?;
        } else {
            let _ = Command::new("xdg-open").arg(crate::config::downloads_dir()).spawn();
        }
    }

    Ok(())
}
