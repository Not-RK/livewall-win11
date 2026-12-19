#[cfg(windows)]
mod win_impl {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, IsIconic, IsWindowVisible, IsZoomed,
    };

    pub fn should_auto_pause(
        pause_fullscreen: bool,
        pause_battery: bool,
        self_hwnd: HWND,
    ) -> bool {
        if pause_battery && is_on_battery_or_saver() {
            return true;
        }
        if pause_fullscreen && is_fullscreen_or_maximized(self_hwnd) {
            return true;
        }
        false
    }

    fn is_on_battery_or_saver() -> bool {
        unsafe {
            let mut status = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut status).is_ok() {
                // ACLineStatus: 0 = Offline (Battery), SystemStatusFlag: 1 = Battery Saver
                if status.ACLineStatus == 0 || status.SystemStatusFlag == 1 {
                    return true;
                }
            }
        }
        false
    }

    fn is_fullscreen_or_maximized(self_hwnd: HWND) -> bool {
        unsafe {
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_BUSY
                    || state == QUNS_RUNNING_D3D_FULL_SCREEN
                    || state == QUNS_PRESENTATION_MODE
                {
                    return true;
                }
            }

            let fg = GetForegroundWindow();
            if fg.0.is_null() || fg == self_hwnd {
                return false;
            }
            if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
                return false;
            }

            let mut buf = [0u16; 64];
            let len = GetClassNameW(fg, &mut buf) as usize;
            let class_name = String::from_utf16_lossy(&buf[..len]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }

            IsZoomed(fg).as_bool()
        }
    }
}

#[cfg(windows)]
pub use win_impl::should_auto_pause;

#[cfg(not(windows))]
pub fn should_auto_pause_linux(pause_fullscreen: bool, pause_battery: bool) -> bool {
    if pause_battery && is_linux_on_battery() {
        return true;
    }
    if pause_fullscreen && is_linux_fullscreen() {
        return true;
    }
    false
}

#[cfg(not(windows))]
fn is_linux_on_battery() -> bool {
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("BAT") {
                if let Ok(status) = std::fs::read_to_string(entry.path().join("status")) {
                    if status.trim().eq_ignore_ascii_case("Discharging") {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(not(windows))]
fn is_linux_fullscreen() -> bool {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        if let Ok(out) = std::process::Command::new("hyprctl")
            .args(["activewindow", "-j"])
            .output()
        {
            if out.status.success() {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                    if v["fullscreen"].as_i64().unwrap_or(0) > 0
                        || v["fullscreenClient"].as_i64().unwrap_or(0) > 0
                    {
                        return true;
                    }
                }
            }
        }
        return false;
    }

    if let Ok(out) = std::process::Command::new("xprop")
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Some(id) = txt.split_whitespace().last() {
                if id.starts_with("0x") && id != "0x0" {
                    if let Ok(win) = std::process::Command::new("xprop")
                        .args(["-id", id, "_NET_WM_STATE"])
                        .output()
                    {
                        let state = String::from_utf8_lossy(&win.stdout);
                        if state.contains("_NET_WM_STATE_FULLSCREEN") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}
