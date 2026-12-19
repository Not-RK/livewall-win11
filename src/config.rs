use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub wallpaper_path: Option<String>,
    #[serde(default)]
    pub recent_wallpapers: Vec<String>,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub watched_folders: Vec<String>,
    #[serde(default)]
    pub per_monitor: bool,
    #[serde(default)]
    pub monitor_wallpapers: HashMap<String, String>,
    #[serde(default)]
    pub active_shader: Option<String>,
    #[serde(default = "default_true")]
    pub shader_mouse_reactive: bool,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default = "default_one")]
    pub playback_speed: f32,
    #[serde(default)]
    pub yt_stream_audio: bool,
    #[serde(default = "default_vol")]
    pub yt_stream_volume: f32,
    #[serde(default)]
    pub ytdlp_cookies_browser: String,
    #[serde(default)]
    pub grade_brightness: f32,
    #[serde(default = "default_one")]
    pub grade_contrast: f32,
    #[serde(default = "default_one")]
    pub grade_saturation: f32,
    pub auto_pause_fullscreen: bool,
    pub auto_pause_battery: bool,
    pub start_with_windows: bool,
    pub smart_downscale: bool,
    #[serde(default = "default_true")]
    pub service_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            wallpaper_path: None,
            recent_wallpapers: Vec::new(),
            favorites: Vec::new(),
            watched_folders: Vec::new(),
            per_monitor: false,
            monitor_wallpapers: HashMap::new(),
            active_shader: None,
            shader_mouse_reactive: true,
            dark_mode: true,
            playback_speed: 1.0,
            yt_stream_audio: false,
            yt_stream_volume: 0.7,
            ytdlp_cookies_browser: String::new(),
            grade_brightness: 0.0,
            grade_contrast: 1.0,
            grade_saturation: 1.0,
            auto_pause_fullscreen: true,
            auto_pause_battery: true,
            start_with_windows: false,
            smart_downscale: true,
            service_enabled: true,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

fn default_vol() -> f32 {
    0.7
}

pub fn app_data_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(windows)]
    let dir = base.join("DeskPresent");
    #[cfg(not(windows))]
    let dir = base.join("deskpresent");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn cache_dir() -> PathBuf {
    let dir = app_data_dir().join("cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn thumbs_dir() -> PathBuf {
    let dir = app_data_dir().join("thumbs");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn downloads_dir() -> PathBuf {
    let dir = app_data_dir().join("downloads");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&data) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn add_recent(&mut self, path: &str) {
        self.recent_wallpapers.retain(|p| !p.eq_ignore_ascii_case(path));
        self.recent_wallpapers.insert(0, path.to_string());
        self.recent_wallpapers.truncate(50);
    }

    pub fn is_favorite(&self, path: &str) -> bool {
        self.favorites.iter().any(|p| p.eq_ignore_ascii_case(path))
    }

    pub fn toggle_favorite(&mut self, path: &str) {
        if self.is_favorite(path) {
            self.favorites.retain(|p| !p.eq_ignore_ascii_case(path));
        } else {
            self.favorites.push(path.to_string());
        }
    }

    pub fn remove_wallpaper(&mut self, path: &str) {
        self.recent_wallpapers.retain(|p| !p.eq_ignore_ascii_case(path));
        self.favorites.retain(|p| !p.eq_ignore_ascii_case(path));
    }

    pub fn add_folder_and_scan(&mut self, folder: &Path) -> usize {
        let folder_str = folder.to_string_lossy().into_owned();
        if !self.watched_folders.iter().any(|f| f.eq_ignore_ascii_case(&folder_str)) {
            self.watched_folders.push(folder_str);
        }
        scan_dir_into(folder, &mut self.recent_wallpapers)
    }

    pub fn scan_watched_folders(&mut self) -> usize {
        let folders = self.watched_folders.clone();
        let mut added = 0;
        for f in folders {
            added += scan_dir_into(Path::new(&f), &mut self.recent_wallpapers);
        }
        added
    }
}

fn scan_dir_into(dir: &Path, list: &mut Vec<String>) -> usize {
    let mut added = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_lowercase())
                    .unwrap_or_default();
                if matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "gif" | "m4v" | "avi" | "wmv") {
                    let s = p.to_string_lossy().into_owned();
                    if !list.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
                        list.push(s);
                        added += 1;
                    }
                }
            }
        }
    }
    list.truncate(50);
    added
}

/// Looks for a tool in `<exe_dir>\tools\<name>.exe` first, then `<exe_dir>\<name>.exe`, then falls back to `PATH`.
pub fn find_tool(name: &str) -> String {
    #[cfg(windows)]
    let exe_name = format!("{name}.exe");
    #[cfg(not(windows))]
    let exe_name = name.to_string();

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            let in_tools = dir.join("tools").join(&exe_name);
            if in_tools.exists() {
                return in_tools.to_string_lossy().into_owned();
            }
            let beside_exe = dir.join(&exe_name);
            if beside_exe.exists() {
                return beside_exe.to_string_lossy().into_owned();
            }
        }
    }
    #[cfg(not(windows))]
    {
        for prefix in ["/usr/local/bin", "/usr/bin"] {
            let sys_bin = Path::new(prefix).join(&exe_name);
            if sys_bin.exists() {
                return sys_bin.to_string_lossy().into_owned();
            }
        }
    }
    if Path::new(&exe_name).exists() {
        return exe_name;
    }
    name.to_string()
}

#[cfg(windows)]
pub fn set_startup(enable: bool) {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "DeskPresent\0".encode_utf16().collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"\0", exe.to_string_lossy());
                    let wide: Vec<u16> = cmd.encode_utf16().collect();
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * 2,
                    );
                    let _ = RegSetValueExW(
                        hkey,
                        PCWSTR(value_name.as_ptr()),
                        0,
                        REG_SZ,
                        Some(bytes),
                    );
                }
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

#[cfg(not(windows))]
pub fn daemon_sock_path() -> String {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    format!("{base}/deskpresent_daemon.sock")
}

#[cfg(not(windows))]
pub fn set_startup(enable: bool) {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    let Some(cfg_dir) = base else { return };
    let autostart_dir = cfg_dir.join("autostart");
    let desktop_file = autostart_dir.join("deskpresent.desktop");
    if enable {
        let _ = fs::create_dir_all(&autostart_dir);
        if let Ok(exe) = std::env::current_exe() {
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=DeskPresent\nExec=\"{}\" --daemon\nX-GNOME-Autostart-enabled=true\n",
                exe.to_string_lossy()
            );
            let _ = fs::write(desktop_file, content);
        }
    } else {
        let _ = fs::remove_file(desktop_file);
    }
}
