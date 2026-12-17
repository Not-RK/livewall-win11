#![windows_subsystem = "windows"]

mod autopause;
mod config;
mod desktop;
mod ffmpeg;
mod media;
mod panel;

use config::{set_startup, AppConfig};
use ffmpeg::WM_CACHE_READY;
use media::NativeMediaPlayer;
use panel::{
    create_quick_panel, sync_panel_state, toggle_panel, IDC_BTN_CLEAR_CACHE, IDC_BTN_PLAY_PAUSE,
    IDC_BTN_SELECT, IDC_CHK_BAT, IDC_CHK_DOWNSCALE, IDC_CHK_FS, IDC_CHK_STARTUP, WM_PANEL_APPLY_IDX,
    WM_PANEL_CMD,
};
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetMessageW, LoadIconW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetTimer, TrackPopupMenu, TranslateMessage, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WINDOW_EX_STYLE, WM_COMMAND,
    WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

const WM_TRAYICON: u32 = 0x8000 + 1;
const TIMER_AUTOPAUSE: usize = 1;

const IDM_OPEN_PANEL: usize = 1000;
const IDM_SELECT: usize = 1001;
const IDM_PLAY_PAUSE: usize = 1002;
const IDM_AUTOPAUSE_FS: usize = 1003;
const IDM_AUTOPAUSE_BAT: usize = 1004;
const IDM_STARTUP: usize = 1005;
const IDM_CLEAR_CACHE: usize = 1006;
const IDM_EXIT: usize = 1007;
const IDM_TOGGLE_DOWNSCALE: usize = 1008;

struct AppState {
    config: AppConfig,
    player: NativeMediaPlayer,
    host_hwnd: HWND,
    panel_hwnd: HWND,
    was_auto_paused: bool,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn play_with_instant_cache(st: &mut AppState, orig_path: &str, tray_hwnd: HWND) {
    let cached = ffmpeg::get_cached_path(orig_path);
    if cached.exists() {
        st.player.start(&cached.to_string_lossy());
    } else {
        st.player.start(orig_path);
        if st.config.smart_downscale {
            ffmpeg::prepare_video_async(orig_path.to_string(), tray_hwnd.0 as isize);
        }
    }
}

fn apply_wallpaper_path(tray_hwnd: HWND, path_str: String) {
    STATE.with(|s| {
        if let Some(ref mut st) = *s.borrow_mut() {
            st.config.wallpaper_path = Some(path_str.clone());
            st.config.add_recent(&path_str);
            st.config.save();
            play_with_instant_cache(st, &path_str, tray_hwnd);
            unsafe { sync_panel_state(st.panel_hwnd, &st.config) };
        }
    });
}

fn main() {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("LiveWallTrayClass");
        let host_class = w!("LiveWallHostClass");

        let wc_host = WNDCLASSW {
            lpfnWndProc: Some(host_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: host_class,
            ..Default::default()
        };
        RegisterClassW(&wc_host);

        let wc_tray = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc_tray);

        let tray_hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("LiveWall"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinstance,
            None,
        )
        .expect("Failed to create tray window");

        let host_hwnd =
            desktop::create_wallpaper_host(host_class).expect("Failed to create host window");
        let panel_hwnd = create_quick_panel(tray_hwnd);

        let config = AppConfig::load();
        let player = NativeMediaPlayer::new(host_hwnd);

        STATE.with(|s| {
            let mut app = AppState {
                config: config.clone(),
                player,
                host_hwnd,
                panel_hwnd,
                was_auto_paused: false,
            };
            if let Some(ref path) = config.wallpaper_path {
                play_with_instant_cache(&mut app, path, tray_hwnd);
            }
            *s.borrow_mut() = Some(app);
        });

        add_tray_icon(tray_hwnd);
        SetTimer(tray_hwnd, TIMER_AUTOPAUSE, 750, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(tray_hwnd);
    }
}

unsafe fn add_tray_icon(hwnd: HWND) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
        ..Default::default()
    };
    let tip: Vec<u16> = "LiveWall - Click for Quick-Panel\0"
        .encode_utf16()
        .collect();
    let len = tip.len().min(nid.szTip.len());
    nid.szTip[..len].copy_from_slice(&tip[..len]);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            match lparam.0 as u32 {
                WM_LBUTTONUP => {
                    STATE.with(|s| {
                        if let Some(ref st) = *s.borrow() {
                            toggle_panel(st.panel_hwnd, &st.config);
                        }
                    });
                }
                WM_RBUTTONUP => {
                    show_context_menu(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_PANEL_CMD => {
            let id = wparam.0;
            match id {
                IDC_BTN_SELECT => handle_menu_command(hwnd, IDM_SELECT),
                IDC_BTN_PLAY_PAUSE => handle_menu_command(hwnd, IDM_PLAY_PAUSE),
                IDC_CHK_FS => handle_menu_command(hwnd, IDM_AUTOPAUSE_FS),
                IDC_CHK_BAT => handle_menu_command(hwnd, IDM_AUTOPAUSE_BAT),
                IDC_CHK_DOWNSCALE => handle_menu_command(hwnd, IDM_TOGGLE_DOWNSCALE),
                IDC_CHK_STARTUP => handle_menu_command(hwnd, IDM_STARTUP),
                IDC_BTN_CLEAR_CACHE => handle_menu_command(hwnd, IDM_CLEAR_CACHE),
                _ => {}
            }
            LRESULT(0)
        }
        WM_PANEL_APPLY_IDX => {
            let slot = wparam.0;
            let picked = STATE.with(|s| {
                s.borrow()
                    .as_ref()
                    .and_then(|st| st.config.recent_wallpapers.get(slot).cloned())
            });
            if let Some(path) = picked {
                apply_wallpaper_path(hwnd, path);
            }
            LRESULT(0)
        }
        WM_CACHE_READY => {
            if lparam.0 != 0 {
                let orig_path = Box::from_raw(lparam.0 as *mut String);
                STATE.with(|s| {
                    if let Some(ref mut st) = *s.borrow_mut() {
                        if st.config.wallpaper_path.as_deref() == Some(orig_path.as_str()) {
                            let cached = ffmpeg::get_cached_path(&orig_path);
                            if cached.exists() {
                                st.player.start(&cached.to_string_lossy());
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_AUTOPAUSE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    let should_pause = autopause::should_auto_pause(
                        st.config.auto_pause_fullscreen,
                        st.config.auto_pause_battery,
                        st.host_hwnd,
                    );
                    if should_pause && !st.was_auto_paused {
                        st.player.set_paused(true);
                        st.was_auto_paused = true;
                    } else if !should_pause && st.was_auto_paused {
                        st.player.set_paused(false);
                        st.was_auto_paused = false;
                    }
                }
            });
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            handle_menu_command(hwnd, cmd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    let hmenu = CreatePopupMenu().unwrap_or_default();
    if hmenu.0.is_null() {
        return;
    }

    let (fs_flag, bat_flag, start_flag) = STATE.with(|s| {
        if let Some(ref st) = *s.borrow() {
            (
                if st.config.auto_pause_fullscreen { MF_CHECKED } else { MF_UNCHECKED },
                if st.config.auto_pause_battery { MF_CHECKED } else { MF_UNCHECKED },
                if st.config.start_with_windows { MF_CHECKED } else { MF_UNCHECKED },
            )
        } else {
            (MF_UNCHECKED, MF_UNCHECKED, MF_UNCHECKED)
        }
    });

    let _ = AppendMenuW(hmenu, MF_STRING, IDM_OPEN_PANEL, w!("Open Quick-Panel"));
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_SELECT, w!("Select Wallpaper..."));
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_PLAY_PAUSE, w!("Play / Pause"));
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(hmenu, MF_STRING | fs_flag, IDM_AUTOPAUSE_FS, w!("Auto-Pause on Fullscreen"));
    let _ = AppendMenuW(hmenu, MF_STRING | bat_flag, IDM_AUTOPAUSE_BAT, w!("Auto-Pause on Battery"));
    let _ = AppendMenuW(hmenu, MF_STRING | start_flag, IDM_STARTUP, w!("Start with Windows"));
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_CLEAR_CACHE, w!("Clear 1080p Cache"));
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_EXIT, w!("Exit"));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(hmenu, TPM_BOTTOMALIGN | TPM_LEFTALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(hmenu);
}

unsafe fn handle_menu_command(hwnd: HWND, cmd: usize) {
    match cmd {
        IDM_OPEN_PANEL => {
            STATE.with(|s| {
                if let Some(ref st) = *s.borrow() {
                    toggle_panel(st.panel_hwnd, &st.config);
                }
            });
        }
        IDM_SELECT => {
            if let Some(file) = rfd::FileDialog::new()
                .add_filter("Video Files", &["mp4", "mkv", "webm", "mov"])
                .pick_file()
            {
                let path_str = file.to_string_lossy().into_owned();
                apply_wallpaper_path(hwnd, path_str);
            }
        }
        IDM_PLAY_PAUSE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.player.toggle_pause();
                }
            });
        }
        IDM_AUTOPAUSE_FS => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.auto_pause_fullscreen = !st.config.auto_pause_fullscreen;
                    st.config.save();
                    sync_panel_state(st.panel_hwnd, &st.config);
                }
            });
        }
        IDM_AUTOPAUSE_BAT => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.auto_pause_battery = !st.config.auto_pause_battery;
                    st.config.save();
                    sync_panel_state(st.panel_hwnd, &st.config);
                }
            });
        }
        IDM_STARTUP => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.start_with_windows = !st.config.start_with_windows;
                    set_startup(st.config.start_with_windows);
                    st.config.save();
                    sync_panel_state(st.panel_hwnd, &st.config);
                }
            });
        }
        IDM_TOGGLE_DOWNSCALE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.smart_downscale = !st.config.smart_downscale;
                    st.config.save();
                    sync_panel_state(st.panel_hwnd, &st.config);
                }
            });
        }
        IDM_CLEAR_CACHE => {
            let _ = ffmpeg::clear_cache();
        }
        IDM_EXIT => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.player.stop();
                }
            });
            PostQuitMessage(0);
        }
        _ => {}
    }
}
