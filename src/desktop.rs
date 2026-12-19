#[cfg(windows)]
use windows::core::{w, PCWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, EnumWindows, FindWindowExW, FindWindowW, GetSystemMetrics,
    SendMessageTimeoutW, SetParent, SetWindowPos, HWND_BOTTOM, SMTO_NORMAL, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

#[cfg(windows)]
const WM_SPAWN_WORKER: u32 = 0x052C;

#[derive(Debug, Clone)]
pub struct MonitorRect {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[cfg(windows)]
unsafe extern "system" fn monitor_enum_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<MonitorRect>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
        let len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..len]);
        let r = info.monitorInfo.rcMonitor;
        list.push(MonitorRect {
            name,
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        });
    }
    BOOL(1)
}

#[cfg(windows)]
pub fn enumerate_monitors() -> Vec<MonitorRect> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(monitor_enum_proc),
            LPARAM(&mut list as *mut Vec<MonitorRect> as isize),
        );
    }
    list
}

#[cfg(windows)]
unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let def_view = FindWindowExW(hwnd, HWND::default(), w!("SHELLDLL_DefView"), PCWSTR::null())
        .unwrap_or_default();
    if !def_view.0.is_null() {
        let worker_w = FindWindowExW(HWND::default(), hwnd, w!("WorkerW"), PCWSTR::null())
            .unwrap_or_default();
        if !worker_w.0.is_null() {
            let out_ptr = lparam.0 as *mut HWND;
            *out_ptr = worker_w;
            return BOOL(0);
        }
    }
    BOOL(1)
}

/// Finds the desktop WorkerW window behind icons.
/// Supports Windows 11 24H2/25H2/26H2+ (WorkerW as child of Progman) and older builds.
#[cfg(windows)]
pub fn find_desktop_workerw() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).unwrap_or_default();
        if progman.0.is_null() {
            return None;
        }

        let mut _result = 0usize;
        let _ = SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKER,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1000,
            Some(&mut _result),
        );

        let child_worker =
            FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
                .unwrap_or_default();
        if !child_worker.0.is_null() {
            return Some(child_worker);
        }

        let mut worker_w = HWND::default();
        let _ = EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut worker_w as *mut HWND as isize),
        );
        if !worker_w.0.is_null() {
            return Some(worker_w);
        }

        Some(progman)
    }
}

#[cfg(windows)]
pub fn create_wallpaper_host_rect(
    class_name: PCWSTR,
    x: i32,
    y: i32,
    w_px: i32,
    h_px: i32,
) -> Option<HWND> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);

        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class_name,
            w!("DeskPresentHost"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            w_px,
            h_px,
            HWND::default(),
            None,
            None,
            None,
        )
        .ok()?;

        if let Some(parent) = find_desktop_workerw() {
            let _ = SetParent(hwnd, parent);
        }

        let _ = SetWindowPos(
            hwnd,
            HWND_BOTTOM,
            x - vx,
            y - vy,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );

        Some(hwnd)
    }
}

/// Creates a borderless host window covering the full virtual screen.
#[cfg(windows)]
pub fn create_wallpaper_host(class_name: PCWSTR) -> Option<HWND> {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w_px = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h_px = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        create_wallpaper_host_rect(class_name, x, y, w_px, h_px)
    }
}

#[cfg(not(windows))]
pub fn enumerate_monitors() -> Vec<MonitorRect> {
    let mut list = Vec::new();

    // Primary: Hyprland (Wayland)
    if let Ok(out) = std::process::Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
    {
        if out.status.success() {
            if let Ok(serde_json::Value::Array(items)) = serde_json::from_slice(&out.stdout) {
                for m in items {
                    let name = m["name"].as_str().unwrap_or("Display").to_string();
                    let x = m["x"].as_i64().unwrap_or(0) as i32;
                    let y = m["y"].as_i64().unwrap_or(0) as i32;
                    let w = m["width"].as_i64().unwrap_or(1920) as i32;
                    let h = m["height"].as_i64().unwrap_or(1080) as i32;
                    list.push(MonitorRect { name, x, y, w, h });
                }
            }
        }
    }
    if !list.is_empty() {
        return list;
    }

    // Fallback: X11 xrandr
    if let Ok(out) = std::process::Command::new("xrandr").arg("--query").output() {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                if !line.contains(" connected ") {
                    continue;
                }
                let name = line.split_whitespace().next().unwrap_or("Display").to_string();
                let mut rect = (0, 0, 1920, 1080);
                for tok in line.split_whitespace() {
                    if let Some((wh, xy)) = tok.split_once('+') {
                        if let Some((w_s, h_s)) = wh.split_once('x') {
                            let mut xy_parts = xy.split('+');
                            if let (Ok(w), Ok(h), Some(xs), Some(ys)) = (
                                w_s.parse::<i32>(),
                                h_s.parse::<i32>(),
                                xy_parts.next(),
                                xy_parts.next(),
                            ) {
                                if let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) {
                                    rect = (x, y, w, h);
                                    break;
                                }
                            }
                        }
                    }
                }
                list.push(MonitorRect {
                    name,
                    x: rect.0,
                    y: rect.1,
                    w: rect.2,
                    h: rect.3,
                });
            }
        }
    }

    if list.is_empty() {
        list.push(MonitorRect {
            name: "ALL".to_string(),
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
    }
    list
}
