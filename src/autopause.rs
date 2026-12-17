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
