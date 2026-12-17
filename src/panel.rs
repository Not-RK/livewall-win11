use crate::config::AppConfig;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, GetStockObject, BLACK_BRUSH, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, HBRUSH, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetDlgItem, GetSystemMetrics,
    IsWindowVisible, MoveWindow, PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow,
    SetWindowTextW, ShowWindow, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, LBN_DBLCLK,
    LBS_NOTIFY, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, MINMAXINFO, SM_CXSCREEN, SM_CYSCREEN,
    SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW, WM_CLOSE, WM_COMMAND,
    WM_GETMINMAXINFO, WM_SETFONT,
    WM_SIZE, WNDCLASSW, WS_BORDER, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

pub const IDC_BTN_SELECT: usize = 2001;
pub const IDC_BTN_PLAY_PAUSE: usize = 2002;
pub const IDC_CHK_FS: usize = 2003;
pub const IDC_CHK_BAT: usize = 2004;
pub const IDC_CHK_STARTUP: usize = 2005;
pub const IDC_BTN_CLEAR_CACHE: usize = 2006;
pub const IDC_CHK_DOWNSCALE: usize = 2007;
pub const IDC_BTN_APPLY_SEL: usize = 2008;
pub const IDC_LIST_RECENT: usize = 2010;
pub const IDC_LBL_STATUS: usize = 2011;
pub const IDC_LBL_SECTION_SETTINGS: usize = 2012;
pub const IDC_LBL_SECTION_LIBRARY: usize = 2013;

pub const WM_PANEL_CMD: u32 = 0x8000 + 10;
pub const WM_PANEL_APPLY_IDX: u32 = 0x8000 + 11;

static mut TRAY_HWND_TARGET: isize = 0;

pub unsafe fn create_quick_panel(tray_hwnd: HWND) -> HWND {
    TRAY_HWND_TARGET = tray_hwnd.0 as isize;
    let hinstance = GetModuleHandleW(None).unwrap_or_default();
    let class_name = w!("LiveWallDashboardClass");

    let wc = WNDCLASSW {
        lpfnWndProc: Some(panel_wnd_proc),
        hInstance: hinstance.into(),
        hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
        lpszClassName: class_name,
        ..Default::default()
    };
    RegisterClassW(&wc);

    let width = 720;
    let height = 520;
    let sx = GetSystemMetrics(SM_CXSCREEN);
    let sy = GetSystemMetrics(SM_CYSCREEN);
    let x = ((sx - width) / 2).max(0);
    let y = ((sy - height) / 2).max(0);

    let hwnd = CreateWindowExW(
        Default::default(),
        class_name,
        w!("LiveWall — Windows 11 Live Wallpaper"),
        WS_OVERLAPPEDWINDOW,
        x,
        y,
        width,
        height,
        HWND::default(),
        None,
        hinstance,
        None,
    )
    .expect("Failed to create dashboard window");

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
        -15,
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

    let add_ctrl = |cls: PCWSTR, id: usize, text: PCWSTR, style: u32| {
        let ctrl = CreateWindowExW(
            Default::default(),
            cls,
            text,
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            0,
            0,
            100,
            30,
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

    add_ctrl(w!("BUTTON"), IDC_BTN_SELECT, w!("+ Select Video Wallpaper..."), BS_PUSHBUTTON as u32);
    add_ctrl(w!("BUTTON"), IDC_BTN_PLAY_PAUSE, w!("Play / Pause"), BS_PUSHBUTTON as u32);
    add_ctrl(w!("BUTTON"), IDC_BTN_CLEAR_CACHE, w!("Clear 1080p Cache"), BS_PUSHBUTTON as u32);

    add_ctrl(w!("STATIC"), IDC_LBL_SECTION_SETTINGS, w!("Playback & Smart Auto-Pause"), 0);
    add_ctrl(w!("BUTTON"), IDC_CHK_FS, w!("Auto-Pause on Fullscreen / Maximized Apps"), BS_AUTOCHECKBOX as u32);
    add_ctrl(w!("BUTTON"), IDC_CHK_BAT, w!("Auto-Pause on Battery / Power Saver"), BS_AUTOCHECKBOX as u32);
    add_ctrl(w!("BUTTON"), IDC_CHK_DOWNSCALE, w!("Smart 1080p iGPU Auto-Optimize (FFmpeg)"), BS_AUTOCHECKBOX as u32);
    add_ctrl(w!("BUTTON"), IDC_CHK_STARTUP, w!("Start with Windows"), BS_AUTOCHECKBOX as u32);

    add_ctrl(w!("STATIC"), IDC_LBL_SECTION_LIBRARY, w!("Wallpaper Library (Double-click to apply)"), 0);
    add_ctrl(
        w!("LISTBOX"),
        IDC_LIST_RECENT,
        w!(""),
        (LBS_NOTIFY as u32) | WS_BORDER.0 | WS_VSCROLL.0,
    );
    add_ctrl(w!("BUTTON"), IDC_BTN_APPLY_SEL, w!("Apply Selected Wallpaper"), BS_PUSHBUTTON as u32);
    add_ctrl(w!("STATIC"), IDC_LBL_STATUS, w!("Active: None"), 0);

    layout_controls(hwnd);
    hwnd
}

unsafe fn layout_controls(hwnd: HWND) {
    let mut rc = RECT::default();
    if GetClientRect(hwnd, &mut rc).is_err() {
        return;
    }
    let w = (rc.right - rc.left).max(480);
    let h = (rc.bottom - rc.top).max(380);
    let pad = 16;

    let mv = |id: usize, x: i32, y: i32, cw: i32, ch: i32| {
        if let Ok(ctrl) = GetDlgItem(hwnd, id as i32) {
            let _ = MoveWindow(ctrl, x, y, cw, ch, true);
        }
    };

    // Top Action Bar
    mv(IDC_BTN_SELECT, pad, 14, 210, 34);
    mv(IDC_BTN_PLAY_PAUSE, pad + 222, 14, 130, 34);
    mv(IDC_BTN_CLEAR_CACHE, w - pad - 160, 14, 160, 34);

    // Settings Section
    mv(IDC_LBL_SECTION_SETTINGS, pad, 62, w - pad * 2, 22);
    let col_w = (w - pad * 3) / 2;
    mv(IDC_CHK_FS, pad, 88, col_w, 24);
    mv(IDC_CHK_BAT, pad + col_w + pad, 88, col_w, 24);
    mv(IDC_CHK_DOWNSCALE, pad, 118, col_w, 24);
    mv(IDC_CHK_STARTUP, pad + col_w + pad, 118, col_w, 24);

    // Library Section (fills remaining vertical space cleanly on resize!)
    mv(IDC_LBL_SECTION_LIBRARY, pad, 156, w - pad * 2, 22);
    let list_top = 182;
    let footer_h = 74;
    let list_h = (h - list_top - footer_h).max(100);
    mv(IDC_LIST_RECENT, pad, list_top, w - pad * 2, list_h);

    let btn_y = list_top + list_h + 10;
    mv(IDC_BTN_APPLY_SEL, pad, btn_y, 200, 32);
    mv(IDC_LBL_STATUS, pad + 214, btn_y + 6, (w - pad * 2 - 214).max(120), 22);
}

pub unsafe fn toggle_panel(panel: HWND, config: &AppConfig) {
    if IsWindowVisible(panel).as_bool() {
        let _ = ShowWindow(panel, SW_HIDE);
    } else {
        sync_panel_state(panel, config);
        let _ = ShowWindow(panel, SW_RESTORE);
        let _ = ShowWindow(panel, SW_SHOW);
        let _ = SetForegroundWindow(panel);
    }
}

pub unsafe fn sync_panel_state(panel: HWND, config: &AppConfig) {
    let set_chk = |id: usize, val: bool| {
        if let Ok(ctrl) = GetDlgItem(panel, id as i32) {
            SendMessageW(ctrl, BM_SETCHECK, WPARAM(if val { 1 } else { 0 }), LPARAM(0));
        }
    };
    set_chk(IDC_CHK_FS, config.auto_pause_fullscreen);
    set_chk(IDC_CHK_BAT, config.auto_pause_battery);
    set_chk(IDC_CHK_DOWNSCALE, config.smart_downscale);
    set_chk(IDC_CHK_STARTUP, config.start_with_windows);

    if let Ok(list) = GetDlgItem(panel, IDC_LIST_RECENT as i32) {
        SendMessageW(list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for path in &config.recent_wallpapers {
            let name = Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            let entry = HSTRING::from(format!("{name}   —   {path}"));
            SendMessageW(list, LB_ADDSTRING, WPARAM(0), LPARAM(entry.as_ptr() as isize));
        }
    }

    if let Ok(lbl) = GetDlgItem(panel, IDC_LBL_STATUS as i32) {
        let active = config
            .wallpaper_path
            .as_deref()
            .and_then(|p| Path::new(p).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "None".to_string());
        let status_txt = HSTRING::from(format!("Active: {active} (Native Media Foundation)"));
        let _ = SetWindowTextW(lbl, &status_txt);
    }
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            if lparam.0 != 0 {
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                mmi.ptMinTrackSize = POINT { x: 520, y: 420 };
            }
            LRESULT(0)
        }
        WM_SIZE => {
            layout_controls(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = (wparam.0 >> 16) & 0xFFFF;
            let target = HWND(TRAY_HWND_TARGET as *mut _);

            if id == IDC_LIST_RECENT && code as u32 == LBN_DBLCLK {
                if let Ok(list) = GetDlgItem(hwnd, IDC_LIST_RECENT as i32) {
                    let sel = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if sel >= 0 {
                        let _ = PostMessageW(target, WM_PANEL_APPLY_IDX, WPARAM(sel as usize), LPARAM(0));
                    }
                }
            } else if id == IDC_BTN_APPLY_SEL {
                if let Ok(list) = GetDlgItem(hwnd, IDC_LIST_RECENT as i32) {
                    let sel = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if sel >= 0 {
                        let _ = PostMessageW(target, WM_PANEL_APPLY_IDX, WPARAM(sel as usize), LPARAM(0));
                    }
                }
            } else if id >= IDC_BTN_SELECT && id <= IDC_CHK_DOWNSCALE {
                let _ = PostMessageW(target, WM_PANEL_CMD, WPARAM(id), LPARAM(0));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
