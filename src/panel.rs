use crate::config::AppConfig;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, GetStockObject, BLACK_BRUSH, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    DEFAULT_PITCH, FF_DONTCARE, HBRUSH, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, GetWindowRect, IsWindowVisible,
    PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowPos, SetWindowTextW,
    ShowWindow, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, HWND_TOPMOST,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WM_CLOSE, WM_COMMAND,
    WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_OVERLAPPED, WS_SYSMENU,
    WS_VISIBLE,
};

pub const IDC_BTN_SELECT: usize = 2001;
pub const IDC_BTN_PLAY_PAUSE: usize = 2002;
pub const IDC_CHK_FS: usize = 2003;
pub const IDC_CHK_BAT: usize = 2004;
pub const IDC_CHK_STARTUP: usize = 2005;
pub const IDC_BTN_CLEAR_CACHE: usize = 2006;
pub const IDC_RECENT_BASE: usize = 2100; // 2100..2104

pub const WM_PANEL_CMD: u32 = 0x8000 + 10;

static mut TRAY_HWND_TARGET: isize = 0;

pub unsafe fn create_quick_panel(tray_hwnd: HWND) -> HWND {
    TRAY_HWND_TARGET = tray_hwnd.0 as isize;
    let hinstance = GetModuleHandleW(None).unwrap_or_default();
    let class_name = w!("LiveWallQuickPanel");

    let wc = WNDCLASSW {
        lpfnWndProc: Some(panel_wnd_proc),
        hInstance: hinstance.into(),
        hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
        lpszClassName: class_name,
        ..Default::default()
    };
    RegisterClassW(&wc);

    let width = 340;
    let height = 410;
    let sx = GetSystemMetrics(SM_CXSCREEN);
    let sy = GetSystemMetrics(SM_CYSCREEN);
    let x = (sx - width - 16).max(0);
    let y = (sy - height - 56).max(0);

    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class_name,
        w!("LiveWall Quick-Panel"),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
        x,
        y,
        width,
        height,
        HWND::default(),
        None,
        hinstance,
        None,
    )
    .expect("Failed to create quick panel");

    // Apply Windows 11 Dark Mode + Mica + Rounded Corners
    let dark: BOOL = BOOL(1);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const _ as _,
        std::mem::size_of::<BOOL>() as u32,
    );
    let backdrop = DWMSBT_MAINWINDOW.0;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE,
        &backdrop as *const _ as _,
        std::mem::size_of::<i32>() as u32,
    );
    let corner = DWMWCP_ROUND.0;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as _,
        std::mem::size_of::<i32>() as u32,
    );

    let font = CreateFontW(
        -14,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        w!("Segoe UI"),
    );

    let add_btn = |id: usize, text: PCWSTR, bx: i32, by: i32, bw: i32, bh: i32, style: u32| {
        let ctrl = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            text,
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            bx,
            by,
            bw,
            bh,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut _),
            hinstance,
            None,
        )
        .unwrap_or_default();
        if !font.0.is_null() {
            SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        }
        ctrl
    };

    add_btn(IDC_BTN_SELECT, w!("Select Wallpaper..."), 16, 14, 150, 32, BS_PUSHBUTTON as u32);
    add_btn(IDC_BTN_PLAY_PAUSE, w!("Play / Pause"), 176, 14, 132, 32, BS_PUSHBUTTON as u32);

    add_btn(IDC_CHK_FS, w!("Auto-Pause on Fullscreen / Maximized"), 16, 58, 292, 24, BS_AUTOCHECKBOX as u32);
    add_btn(IDC_CHK_BAT, w!("Auto-Pause on Battery / Saver"), 16, 86, 292, 24, BS_AUTOCHECKBOX as u32);
    add_btn(IDC_CHK_STARTUP, w!("Start with Windows"), 16, 114, 292, 24, BS_AUTOCHECKBOX as u32);

    // Recent wallpapers buttons (up to 5)
    for i in 0..5 {
        let by = 152 + (i as i32) * 34;
        add_btn(IDC_RECENT_BASE + i, w!("(Empty slot)"), 16, by, 292, 28, BS_PUSHBUTTON as u32);
    }

    add_btn(IDC_BTN_CLEAR_CACHE, w!("Clear 1080p Cache"), 16, 330, 292, 30, BS_PUSHBUTTON as u32);

    hwnd
}

pub unsafe fn toggle_panel(panel: HWND, config: &AppConfig) {
    if IsWindowVisible(panel).as_bool() {
        let _ = ShowWindow(panel, SW_HIDE);
    } else {
        sync_panel_state(panel, config);
        let mut rect = RECT::default();
        let _ = GetWindowRect(panel, &mut rect);
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let _ = SetWindowPos(
            panel,
            HWND_TOPMOST,
            (sx - w - 16).max(0),
            (sy - h - 56).max(0),
            0,
            0,
            SWP_NOZORDER | SWP_NOSIZE,
        );
        let _ = ShowWindow(panel, SW_SHOW);
        let _ = SetForegroundWindow(panel);
    }
}

pub unsafe fn sync_panel_state(panel: HWND, config: &AppConfig) {
    use windows::Win32::UI::WindowsAndMessaging::GetDlgItem;

    let set_chk = |id: usize, val: bool| {
        if let Ok(ctrl) = GetDlgItem(panel, id as i32) {
            SendMessageW(ctrl, BM_SETCHECK, WPARAM(if val { 1 } else { 0 }), LPARAM(0));
        }
    };
    set_chk(IDC_CHK_FS, config.auto_pause_fullscreen);
    set_chk(IDC_CHK_BAT, config.auto_pause_battery);
    set_chk(IDC_CHK_STARTUP, config.start_with_windows);

    for i in 0..5 {
        if let Ok(ctrl) = GetDlgItem(panel, (IDC_RECENT_BASE + i) as i32) {
            if let Some(path) = config.recent_wallpapers.get(i) {
                let name = Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                let label = HSTRING::from(format!("Recent: {name}"));
                let _ = SetWindowTextW(ctrl, &label);
                let _ = ShowWindow(ctrl, SW_SHOW);
            } else {
                let _ = ShowWindow(ctrl, SW_HIDE);
            }
        }
    }
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id >= IDC_BTN_SELECT {
                let target = HWND(TRAY_HWND_TARGET as *mut _);
                let _ = PostMessageW(target, WM_PANEL_CMD, WPARAM(id), LPARAM(0));
            }
            let _ = BM_GETCHECK;
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
