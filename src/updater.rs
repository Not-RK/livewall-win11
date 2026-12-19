use serde::Deserialize;
use std::fs::File;
use std::io;
use std::process::Command;
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_WEB: &str =
    "https://github.com/Not-RK/livewall-win11/releases/latest";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Not-RK/livewall-win11/releases/latest";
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
    // Primary: GitHub web /releases/latest 302 redirect (no API rate limit / 403).
    let no_redir = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .user_agent("DeskPresent-Updater/0.7")
        .build();

    if let Ok(resp) = no_redir.get(LATEST_RELEASE_WEB).call() {
        if let Some(loc) = resp.header("Location") {
            if let Some(tag) = loc.trim_end_matches('/').rsplit('/').next() {
                if tag.starts_with('v') || tag.starts_with('V') {
                    if parse_ver(tag) > parse_ver(CURRENT_VERSION) {
                        return Ok(Some(UpdateInfo {
                            version: tag.to_string(),
                            setup_url: format!(
                                "https://github.com/Not-RK/livewall-win11/releases/download/{tag}/{UPDATE_ASSET_NAME}"
                            ),
                        }));
                    }
                    return Ok(None);
                }
            }
        }
    }

    // Fallback: GitHub REST API
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .user_agent("DeskPresent-Updater/0.7")
        .build();

    let resp = match agent.get(LATEST_RELEASE_API).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(format!("Update check failed: {e}")),
    };

    let rel: GhRelease = resp
        .into_json()
        .map_err(|e| format!("Invalid release JSON: {e}"))?;

    if parse_ver(&rel.tag_name) > parse_ver(CURRENT_VERSION) {
        if let Some(asset) = rel
            .assets
            .into_iter()
            .find(|a| a.name.eq_ignore_ascii_case(UPDATE_ASSET_NAME))
        {
            return Ok(Some(UpdateInfo {
                version: rel.tag_name,
                setup_url: asset.browser_download_url,
            }));
        }
    }
    Ok(None)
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
        let _ = Command::new("xdg-open").arg(crate::config::downloads_dir()).spawn();
    }

    Ok(())
}
