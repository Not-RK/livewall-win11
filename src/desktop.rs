use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, EnumWindows, FindWindowExW, FindWindowW, GetSystemMetrics, SendMessageTimeoutW,
    SetParent, SetWindowPos, HWND_BOTTOM, SMTO_NORMAL, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_CHILD, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

const WM_SPAWN_WORKER: u32 = 0x052C;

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

        // Windows 11 24H2+ hierarchy: WorkerW is a child of Progman
        let child_worker =
            FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
                .unwrap_or_default();
        if !child_worker.0.is_null() {
            return Some(child_worker);
        }

        // Fallback for older Windows 10 / 11 builds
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

/// Creates a borderless host window parented to the desktop WorkerW.
pub fn create_wallpaper_host(class_name: PCWSTR) -> Option<HWND> {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w_px = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h_px = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class_name,
            w!("LiveWallHost"),
            WS_POPUP | WS_VISIBLE | WS_CHILD,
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
            0,
            0,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );

        Some(hwnd)
    }
}
