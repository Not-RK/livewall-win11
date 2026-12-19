use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, EnumWindows, FindWindowExW, FindWindowW, GetSystemMetrics,
    SendMessageTimeoutW, SetParent, SetWindowPos, HWND_BOTTOM, SMTO_NORMAL, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

const WM_SPAWN_WORKER: u32 = 0x052C;

#[derive(Debug, Clone)]
pub struct MonitorRect {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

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
pub fn create_wallpaper_host(class_name: PCWSTR) -> Option<HWND> {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w_px = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h_px = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        create_wallpaper_host_rect(class_name, x, y, w_px, h_px)
    }
}
