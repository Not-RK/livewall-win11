use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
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
    pub per_monitor: bool,
    #[serde(default)]
    pub monitor_wallpapers: HashMap<String, String>,
    #[serde(default)]
    pub active_shader: Option<String>,
    pub auto_pause_fullscreen: bool,
    pub auto_pause_battery: bool,
    pub start_with_windows: bool,
    pub smart_downscale: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            wallpaper_path: None,
            recent_wallpapers: Vec::new(),
            per_monitor: false,
            monitor_wallpapers: HashMap::new(),
            active_shader: None,
            auto_pause_fullscreen: true,
            auto_pause_battery: true,
            start_with_windows: false,
            smart_downscale: true,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("LiveWall");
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
        self.recent_wallpapers.retain(|p| p != path);
        self.recent_wallpapers.insert(0, path.to_string());
        self.recent_wallpapers.truncate(20);
    }
}

/// Looks for a tool in `<exe_dir>\tools\<name>.exe` first, then `<exe_dir>\<name>.exe`, then falls back to `PATH`.
pub fn find_tool(name: &str) -> String {
    let exe_name = format!("{name}.exe");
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
    if Path::new(&exe_name).exists() {
        return exe_name;
    }
    name.to_string()
}

pub fn set_startup(enable: bool) {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "LiveWall\0".encode_utf16().collect();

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
