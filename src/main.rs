#![cfg_attr(windows, windows_subsystem = "windows")]

mod autopause;
mod config;
mod desktop;
mod ffmpeg;
#[cfg(windows)]
mod media;
mod mpv;
mod online;
mod shader;
mod ui;
mod updater;
mod youtube;

#[cfg(windows)]
mod win_app {
    use super::config::{set_startup, AppConfig};
    use super::ffmpeg::WM_CACHE_READY;
    use super::media::NativeMediaPlayer;
    use super::mpv::MpvPlayer;
    use super::ui::{
        WM_UI_APPLY_WALLPAPER, WM_UI_PLAY_PAUSE, WM_UI_RELOAD_CONFIG, WM_UI_SEEK,
        WM_UI_SET_AUDIO, WM_UI_SET_GRADE, WM_UI_SET_SPEED,
    };
    use super::{autopause, config, desktop, ffmpeg, mpv, shader, ui, youtube};
    use std::cell::RefCell;
    use std::process::{Child, Command};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE,
    };
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
        DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, LoadIconW,
        PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
        TrackPopupMenu, TranslateMessage, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR, MF_STRING,
        MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WINDOW_EX_STYLE, WM_COMMAND,
        WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

const WM_TRAYICON: u32 = 0x8000 + 1;
const WM_STREAM_READY: u32 = 0x8000 + 3;
const WM_GIF_READY: u32 = 0x8000 + 4;
const TIMER_AUTOPAUSE: usize = 1;
const TIMER_LOOP: usize = 2;

const IDM_OPEN_UI: usize = 1000;
const IDM_SELECT: usize = 1001;
const IDM_PLAY_PAUSE: usize = 1002;
const IDM_AUTOPAUSE_FS: usize = 1003;
const IDM_AUTOPAUSE_BAT: usize = 1004;
const IDM_STARTUP: usize = 1005;
const IDM_CLEAR_CACHE: usize = 1006;
const IDM_EXIT: usize = 1007;
const IDM_SERVICE: usize = 1008;

enum WallpaperPlayer {
    Mpv(MpvPlayer),
    Native(NativeMediaPlayer),
}

impl WallpaperPlayer {
    fn new(hwnd: HWND) -> Self {
        if mpv::find_mpv().is_some() {
            Self::Mpv(MpvPlayer::new(hwnd))
        } else {
            Self::Native(NativeMediaPlayer::new(hwnd))
        }
    }

    fn start(&mut self, path: &str, cfg: &AppConfig, muted: bool, vol: f32) -> bool {
        match self {
            Self::Mpv(m) => m.start(
                path,
                cfg.playback_speed,
                muted,
                vol,
                cfg.grade_brightness,
                cfg.grade_contrast,
                cfg.grade_saturation,
            ),
            Self::Native(n) => n.start(path, cfg.playback_speed, muted, vol),
        }
    }

    fn tick_loop(&mut self) {
        if let Self::Native(n) = self {
            n.tick_loop();
        }
    }

    fn stop(&mut self) {
        match self {
            Self::Mpv(m) => m.stop(),
            Self::Native(n) => n.stop(),
        }
    }

    fn set_paused(&mut self, paused: bool) {
        match self {
            Self::Mpv(m) => m.set_paused(paused),
            Self::Native(n) => n.set_paused(paused),
        }
    }

    fn toggle_pause(&mut self) {
        match self {
            Self::Mpv(m) => m.toggle_pause(),
            Self::Native(n) => n.toggle_pause(),
        }
    }

    fn set_playback_speed(&mut self, speed: f32) {
        match self {
            Self::Mpv(m) => m.set_playback_speed(speed),
            Self::Native(n) => n.set_playback_speed(speed),
        }
    }

    fn set_audio(&mut self, muted: bool, volume: f32) {
        match self {
            Self::Mpv(m) => m.set_audio(muted, volume),
            Self::Native(n) => n.set_audio(muted, volume),
        }
    }

    fn set_color_grade(&self, b: f32, c: f32, s: f32) {
        if let Self::Mpv(m) = self {
            m.set_color_grade(b, c, s);
        }
    }

    fn seek_to(&self, secs: f64) {
        match self {
            Self::Mpv(m) => m.seek_to(secs),
            Self::Native(n) => n.seek_to(secs),
        }
    }

    fn get_position(&self) -> (f64, f64, bool) {
        match self {
            Self::Mpv(m) => m.get_position(),
            Self::Native(n) => n.get_position(),
        }
    }
}

struct MonitorSlot {
    hwnd: HWND,
    player: WallpaperPlayer,
    source_path: Option<String>,
}

struct AppState {
    config: AppConfig,
    slots: Vec<MonitorSlot>,
    shader_proc: Option<Child>,
    was_auto_paused: bool,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn open_ui_window() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg("--ui").spawn();
    }
}

fn stop_all_playback(st: &mut AppState) {
    if let Some(mut child) = st.shader_proc.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    for mut slot in st.slots.drain(..) {
        slot.player.stop();
        unsafe {
            let _ = DestroyWindow(slot.hwnd);
        }
    }
}

fn apply_active_mode(st: &mut AppState, tray_hwnd: HWND) {
    stop_all_playback(st);
    if !st.config.service_enabled {
        return;
    }

    if let Some(ref shader_name) = st.config.active_shader {
        if let Ok(exe) = std::env::current_exe() {
            if let Ok(child) = Command::new(exe).args(["--shader", shader_name]).spawn() {
                st.shader_proc = Some(child);
            }
        }
        return;
    }

    let host_class = w!("DeskPresentHostClass");
    if st.config.per_monitor {
        let monitors = desktop::enumerate_monitors();
        for mon in monitors {
            let path_opt = st
                .config
                .monitor_wallpapers
                .get(&mon.name)
                .cloned()
                .or_else(|| st.config.wallpaper_path.clone());
            if let Some(hwnd) =
                desktop::create_wallpaper_host_rect(host_class, mon.x, mon.y, mon.w, mon.h)
            {
                let mut player = WallpaperPlayer::new(hwnd);
                if let Some(ref orig_path) = path_opt {
                    if youtube::is_ytdlp_url(orig_path) {
                        let yt_url = orig_path.clone();
                        let with_audio = st.config.yt_stream_audio;
                        let cookies = st.config.ytdlp_cookies_browser.clone();
                        let hwnd_raw = tray_hwnd.0 as isize;
                        std::thread::spawn(move || {
                            if let Ok(stream) = youtube::resolve_stream_url(&yt_url, with_audio, &cookies) {
                                let payload = Box::into_raw(Box::new((yt_url, stream)));
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_STREAM_READY,
                                        WPARAM(0),
                                        LPARAM(payload as isize),
                                    );
                                }
                            }
                        });
                    } else {
                        let cached = ffmpeg::get_cached_path(orig_path);
                        if cached.exists() {
                            player.start(&cached.to_string_lossy(), &st.config, true, 0.0);
                        } else if orig_path.to_lowercase().ends_with(".gif") {
                            let gif_path = orig_path.clone();
                            let hwnd_raw = tray_hwnd.0 as isize;
                            std::thread::spawn(move || {
                                if let Some(mp4) = ffmpeg::convert_gif_to_mp4(&gif_path) {
                                    let payload = Box::into_raw(Box::new((gif_path, mp4)));
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_GIF_READY,
                                            WPARAM(0),
                                            LPARAM(payload as isize),
                                        );
                                    }
                                }
                            });
                        } else {
                            player.start(orig_path, &st.config, true, 0.0);
                        }
                    }
                }
                st.slots.push(MonitorSlot {
                    hwnd,
                    player,
                    source_path: path_opt,
                });
            }
        }
    } else if let Some(hwnd) = desktop::create_wallpaper_host(host_class) {
        let mut player = WallpaperPlayer::new(hwnd);
        let path_opt = st.config.wallpaper_path.clone();
        if let Some(ref orig_path) = path_opt {
            if youtube::is_ytdlp_url(orig_path) {
                let yt_url = orig_path.clone();
                let with_audio = st.config.yt_stream_audio;
                let cookies = st.config.ytdlp_cookies_browser.clone();
                let hwnd_raw = tray_hwnd.0 as isize;
                std::thread::spawn(move || {
                    if let Ok(stream) = youtube::resolve_stream_url(&yt_url, with_audio, &cookies) {
                        let payload = Box::into_raw(Box::new((yt_url, stream)));
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_STREAM_READY,
                                WPARAM(0),
                                LPARAM(payload as isize),
                            );
                        }
                    }
                });
            } else {
                let cached = ffmpeg::get_cached_path(orig_path);
                if cached.exists() {
                    player.start(&cached.to_string_lossy(), &st.config, true, 0.0);
                } else if orig_path.to_lowercase().ends_with(".gif") {
                    let gif_path = orig_path.clone();
                    let hwnd_raw = tray_hwnd.0 as isize;
                    std::thread::spawn(move || {
                        if let Some(mp4) = ffmpeg::convert_gif_to_mp4(&gif_path) {
                            let payload = Box::into_raw(Box::new((gif_path, mp4)));
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_GIF_READY,
                                    WPARAM(0),
                                    LPARAM(payload as isize),
                                );
                            }
                        }
                    });
                } else {
                    player.start(orig_path, &st.config, true, 0.0);
                }
            }
        }
        st.slots.push(MonitorSlot {
            hwnd,
            player,
            source_path: path_opt,
        });
    }
}

fn apply_wallpaper_path(tray_hwnd: HWND, path_str: String) {
    STATE.with(|s| {
        if let Some(ref mut st) = *s.borrow_mut() {
            st.config.service_enabled = true;
            st.config.active_shader = None;
            st.config.wallpaper_path = Some(path_str.clone());
            st.config.add_recent(&path_str);
            st.config.save();
            apply_active_mode(st, tray_hwnd);
        }
    });
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--ui") {
        ui::run_ui();
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--shader") {
        let name = args.get(pos + 1).cloned().unwrap_or_else(|| "Nebula Drift".to_string());
        shader::run_shader(name);
        return;
    }

    unsafe {
        if let Ok(existing) = FindWindowW(w!("DeskPresentTrayClass"), PCWSTR::null()) {
            if !existing.0.is_null() {
                open_ui_window();
                return;
            }
        }
    }

    unsafe {
        // Opt out of Windows 11 EcoQoS/Power Throttling so wallpaper stays smooth when mouse is idle.
        let power_state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &power_state as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("DeskPresentTrayClass");
        let host_class = w!("DeskPresentHostClass");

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
            w!("DeskPresent"),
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

        let config = AppConfig::load();
        STATE.with(|s| {
            let mut app = AppState {
                config,
                slots: Vec::new(),
                shader_proc: None,
                was_auto_paused: false,
            };
            apply_active_mode(&mut app, tray_hwnd);
            *s.borrow_mut() = Some(app);
        });

        add_tray_icon(tray_hwnd);
        SetTimer(tray_hwnd, TIMER_AUTOPAUSE, 750, None);
        SetTimer(tray_hwnd, TIMER_LOOP, 50, None);
        open_ui_window();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        STATE.with(|s| {
            if let Some(ref mut st) = *s.borrow_mut() {
                stop_all_playback(st);
            }
        });
        remove_tray_icon(tray_hwnd);
    }
}

unsafe fn add_tray_icon(hwnd: HWND) {
    let tray_icon = GetModuleHandleW(None)
        .ok()
        .and_then(|h| LoadIconW(h, PCWSTR(1 as *const u16)).ok())
        .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: tray_icon,
        ..Default::default()
    };
    let tip: Vec<u16> = "DeskPresent - Click to Open Dashboard\0"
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
                WM_LBUTTONUP => open_ui_window(),
                WM_RBUTTONUP => show_context_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_UI_PLAY_PAUSE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    for slot in &mut st.slots {
                        slot.player.toggle_pause();
                    }
                }
            });
            LRESULT(0)
        }
        WM_UI_RELOAD_CONFIG => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config = AppConfig::load();
                }
            });
            LRESULT(0)
        }
        WM_UI_APPLY_WALLPAPER => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    apply_active_mode(st, hwnd);
                }
            });
            LRESULT(0)
        }
        WM_UI_SET_SPEED => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config = AppConfig::load();
                    let spd = st.config.playback_speed;
                    for slot in &mut st.slots {
                        slot.player.set_playback_speed(spd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_UI_SET_GRADE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config = AppConfig::load();
                    let b = st.config.grade_brightness;
                    let c = st.config.grade_contrast;
                    let sat = st.config.grade_saturation;
                    for slot in &st.slots {
                        slot.player.set_color_grade(b, c, sat);
                    }
                }
            });
            LRESULT(0)
        }
        WM_UI_SEEK => {
            let secs = (wparam.0 as f64) / 10.0;
            STATE.with(|s| {
                if let Some(ref st) = *s.borrow() {
                    for slot in &st.slots {
                        slot.player.seek_to(secs);
                    }
                }
            });
            LRESULT(0)
        }
        WM_UI_SET_AUDIO => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config = AppConfig::load();
                    let muted = !st.config.yt_stream_audio;
                    let vol = st.config.yt_stream_volume;
                    for slot in &mut st.slots {
                        if slot.source_path.as_deref().map(youtube::is_ytdlp_url).unwrap_or(false) {
                            slot.player.set_audio(muted, vol);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_STREAM_READY => {
            if lparam.0 != 0 {
                let pair = Box::from_raw(lparam.0 as *mut (String, String));
                let (yt_url, stream_url) = *pair;
                STATE.with(|s| {
                    if let Some(ref mut st) = *s.borrow_mut() {
                        let muted = !st.config.yt_stream_audio;
                        let vol = st.config.yt_stream_volume;
                        for slot in &mut st.slots {
                            if slot.source_path.as_deref() == Some(yt_url.as_str()) {
                                slot.player.start(&stream_url, &st.config, muted, vol);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_GIF_READY => {
            if lparam.0 != 0 {
                let pair = Box::from_raw(lparam.0 as *mut (String, String));
                let (gif_path, mp4_path) = *pair;
                STATE.with(|s| {
                    if let Some(ref mut st) = *s.borrow_mut() {
                        for slot in &mut st.slots {
                            if slot.source_path.as_deref() == Some(gif_path.as_str()) {
                                slot.player.start(&mp4_path, &st.config, true, 0.0);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CACHE_READY => {
            if lparam.0 != 0 {
                let orig_path = Box::from_raw(lparam.0 as *mut String);
                STATE.with(|s| {
                    if let Some(ref mut st) = *s.borrow_mut() {
                        let cached = ffmpeg::get_cached_path(&orig_path);
                        if cached.exists() {
                            let cached_str = cached.to_string_lossy().into_owned();
                            for slot in &mut st.slots {
                                if slot.source_path.as_deref() == Some(orig_path.as_str()) {
                                    slot.player.start(&cached_str, &st.config, true, 0.0);
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_LOOP => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    for slot in &mut st.slots {
                        slot.player.tick_loop();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_AUTOPAUSE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    if let Some(slot) = st.slots.first() {
                        if slot.source_path.as_deref().map(youtube::is_ytdlp_url).unwrap_or(false) {
                            let (cur, dur, paused) = slot.player.get_position();
                            let state_path = config::app_data_dir().join("playback_state.json");
                            let json = format!("{{\"cur\":{cur:.2},\"dur\":{dur:.2},\"paused\":{paused}}}");
                            let _ = std::fs::write(state_path, json);
                        }
                    }
                    let first_hwnd = st.slots.first().map(|s| s.hwnd).unwrap_or_default();
                    let should_pause = autopause::should_auto_pause(
                        st.config.auto_pause_fullscreen,
                        st.config.auto_pause_battery,
                        first_hwnd,
                    );
                    if should_pause && !st.was_auto_paused {
                        for slot in &mut st.slots {
                            slot.player.set_paused(true);
                        }
                        st.was_auto_paused = true;
                    } else if !should_pause && st.was_auto_paused {
                        for slot in &mut st.slots {
                            slot.player.set_paused(false);
                        }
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

    let (svc_flag, fs_flag, bat_flag, start_flag) = STATE.with(|s| {
        if let Some(ref st) = *s.borrow() {
            (
                if st.config.service_enabled { MF_CHECKED } else { MF_UNCHECKED },
                if st.config.auto_pause_fullscreen { MF_CHECKED } else { MF_UNCHECKED },
                if st.config.auto_pause_battery { MF_CHECKED } else { MF_UNCHECKED },
                if st.config.start_with_windows { MF_CHECKED } else { MF_UNCHECKED },
            )
        } else {
            (MF_CHECKED, MF_UNCHECKED, MF_UNCHECKED, MF_UNCHECKED)
        }
    });

    let _ = AppendMenuW(hmenu, MF_STRING, IDM_OPEN_UI, w!("Open DeskPresent Dashboard"));
    let _ = AppendMenuW(hmenu, MF_STRING | svc_flag, IDM_SERVICE, w!("Live Wallpaper Service (ON/OFF)"));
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
        IDM_OPEN_UI => open_ui_window(),
        IDM_SERVICE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.service_enabled = !st.config.service_enabled;
                    st.config.save();
                    apply_active_mode(st, hwnd);
                }
            });
        }
        IDM_SELECT => {
            if let Some(file) = rfd::FileDialog::new()
                .add_filter("Animated Wallpapers", &["mp4", "mkv", "webm", "mov", "gif", "m4v", "avi", "wmv"])
                .pick_file()
            {
                apply_wallpaper_path(hwnd, file.to_string_lossy().into_owned());
            }
        }
        IDM_PLAY_PAUSE => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    for slot in &mut st.slots {
                        slot.player.toggle_pause();
                    }
                }
            });
        }
        IDM_AUTOPAUSE_FS => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.auto_pause_fullscreen = !st.config.auto_pause_fullscreen;
                    st.config.save();
                }
            });
        }
        IDM_AUTOPAUSE_BAT => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.auto_pause_battery = !st.config.auto_pause_battery;
                    st.config.save();
                }
            });
        }
        IDM_STARTUP => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    st.config.start_with_windows = !st.config.start_with_windows;
                    set_startup(st.config.start_with_windows);
                    st.config.save();
                }
            });
        }
        IDM_CLEAR_CACHE => {
            let _ = ffmpeg::clear_cache();
        }
        IDM_EXIT => {
            STATE.with(|s| {
                if let Some(ref mut st) = *s.borrow_mut() {
                    stop_all_playback(st);
                }
            });
            PostQuitMessage(0);
        }
        _ => {}
    }
}
} // mod win_app

#[cfg(not(windows))]
mod linux_app {
    use super::config::{app_data_dir, daemon_sock_path, AppConfig};
    use super::mpv::MpvPlayer;
    use super::ui::{
        WM_UI_APPLY_WALLPAPER, WM_UI_PLAY_PAUSE, WM_UI_RELOAD_CONFIG, WM_UI_SEEK,
        WM_UI_SET_AUDIO, WM_UI_SET_GRADE, WM_UI_SET_SPEED,
    };
    use super::{autopause, desktop, ffmpeg, shader, ui, youtube};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{self, Sender};
    use std::time::Duration;

    enum DaemonMsg {
        Line(String),
        StreamReady(String, String),
        GifReady(String, String),
    }

    struct LinuxSlot {
        player: MpvPlayer,
        source_path: Option<String>,
    }

    struct LinuxState {
        config: AppConfig,
        slots: Vec<LinuxSlot>,
        was_auto_paused: bool,
    }

    fn stop_all(st: &mut LinuxState) {
        for slot in &mut st.slots {
            slot.player.stop();
        }
        st.slots.clear();
    }

    fn export_lock_frame(media_src: &str) {
        let src = media_src.to_string();
        let dest = app_data_dir().join("lock_frame.jpg");
        std::thread::spawn(move || {
            let ffmpeg_bin = super::config::find_tool("ffmpeg");
            let tmp = dest.with_extension("tmp.jpg");
            let status = Command::new(&ffmpeg_bin)
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-ss",
                    "1",
                    "-i",
                    &src,
                    "-vframes",
                    "1",
                    "-update",
                    "1",
                    &tmp.to_string_lossy(),
                ])
                .status();
            if matches!(status, Ok(s) if s.success()) && tmp.exists() {
                let _ = std::fs::rename(&tmp, &dest);
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        });
    }

    fn start_source_for_slot(
        slot: &mut LinuxSlot,
        orig_path: &str,
        cfg: &AppConfig,
        tx: &Sender<DaemonMsg>,
    ) {
        if youtube::is_ytdlp_url(orig_path) {
            let yt_url = orig_path.to_string();
            let with_audio = cfg.yt_stream_audio;
            let cookies = cfg.ytdlp_cookies_browser.clone();
            let tx_c = tx.clone();
            std::thread::spawn(move || {
                if let Ok(stream) = youtube::resolve_stream_url(&yt_url, with_audio, &cookies) {
                    let _ = tx_c.send(DaemonMsg::StreamReady(yt_url, stream));
                }
            });
            return;
        }

        let cached = ffmpeg::get_cached_path(orig_path);
        if cached.exists() {
            let c_str = cached.to_string_lossy().into_owned();
            export_lock_frame(&c_str);
            slot.player.start(
                &c_str,
                cfg.playback_speed,
                true,
                0.0,
                cfg.grade_brightness,
                cfg.grade_contrast,
                cfg.grade_saturation,
            );
        } else if orig_path.to_lowercase().ends_with(".gif") {
            let gif_path = orig_path.to_string();
            let tx_c = tx.clone();
            std::thread::spawn(move || {
                if let Some(mp4) = ffmpeg::convert_gif_to_mp4(&gif_path) {
                    let _ = tx_c.send(DaemonMsg::GifReady(gif_path, mp4));
                }
            });
        } else {
            export_lock_frame(orig_path);
            slot.player.start(
                orig_path,
                cfg.playback_speed,
                true,
                0.0,
                cfg.grade_brightness,
                cfg.grade_contrast,
                cfg.grade_saturation,
            );
        }
    }

    fn apply_active_mode(st: &mut LinuxState, tx: &Sender<DaemonMsg>) {
        stop_all(st);
        if !st.config.service_enabled {
            return;
        }
        if let Some(ref shader_name) = st.config.active_shader {
            if let Ok((canvas_path, glsl_path)) = shader::prepare_linux_shader(shader_name) {
                let mut slot = LinuxSlot {
                    player: MpvPlayer::new(String::new()),
                    source_path: None,
                };
                slot.player.start_shader(&canvas_path, &glsl_path);
                st.slots.push(slot);
            }
            return;
        }
        if st.config.per_monitor {
            for mon in desktop::enumerate_monitors() {
                let path_opt = st
                    .config
                    .monitor_wallpapers
                    .get(&mon.name)
                    .cloned()
                    .or_else(|| st.config.wallpaper_path.clone());
                let mut slot = LinuxSlot {
                    player: MpvPlayer::new(mon.name),
                    source_path: path_opt.clone(),
                };
                if let Some(ref orig_path) = path_opt {
                    start_source_for_slot(&mut slot, orig_path, &st.config, tx);
                }
                st.slots.push(slot);
            }
        } else {
            let path_opt = st.config.wallpaper_path.clone();
            let mut slot = LinuxSlot {
                player: MpvPlayer::new(String::new()),
                source_path: path_opt.clone(),
            };
            if let Some(ref orig_path) = path_opt {
                start_source_for_slot(&mut slot, orig_path, &st.config, tx);
            }
            st.slots.push(slot);
        }
    }

    fn run_daemon() {
        let sock = daemon_sock_path();
        let _ = std::fs::remove_file(&sock);
        let listener = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("Failed to bind daemon socket {sock}: {e}");
                return;
            }
        };

        let (tx, rx) = mpsc::channel::<DaemonMsg>();
        let tx_sock = tx.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim().to_string();
                    if !trimmed.is_empty() {
                        let _ = tx_sock.send(DaemonMsg::Line(trimmed));
                    }
                }
            }
        });

        let mut st = LinuxState {
            config: AppConfig::load(),
            slots: Vec::new(),
            was_auto_paused: false,
        };
        apply_active_mode(&mut st, &tx);

        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(DaemonMsg::Line(line)) => {
                    let mut parts = line.splitn(2, ' ');
                    let head = parts.next().unwrap_or("");
                    let arg = parts.next().unwrap_or("").trim();

                    if head.eq_ignore_ascii_case("quit") || head.eq_ignore_ascii_case("stop_daemon") {
                        stop_all(&mut st);
                        break;
                    } else if head.eq_ignore_ascii_case("stop") {
                        stop_all(&mut st);
                    } else if head.eq_ignore_ascii_case("service_off") {
                        st.config.service_enabled = false;
                        st.config.save();
                        apply_active_mode(&mut st, &tx);
                    } else if head.eq_ignore_ascii_case("service_on") {
                        st.config.service_enabled = true;
                        st.config.save();
                        apply_active_mode(&mut st, &tx);
                    } else if head.eq_ignore_ascii_case("play_pause") {
                        for slot in &mut st.slots {
                            slot.player.toggle_pause();
                        }
                    } else if head.eq_ignore_ascii_case("reload") {
                        st.config = AppConfig::load();
                    } else if head.eq_ignore_ascii_case("apply") {
                        if !arg.is_empty() {
                            st.config.wallpaper_path = Some(arg.to_string());
                            st.config.add_recent(arg);
                            st.config.save();
                        } else {
                            st.config = AppConfig::load();
                        }
                        apply_active_mode(&mut st, &tx);
                    } else if let Ok(msg_id) = head.parse::<u32>() {
                        let wparam = arg.parse::<usize>().unwrap_or(0);
                        match msg_id {
                            WM_UI_PLAY_PAUSE => {
                                for slot in &mut st.slots {
                                    slot.player.toggle_pause();
                                }
                            }
                            WM_UI_RELOAD_CONFIG => {
                                st.config = AppConfig::load();
                            }
                            WM_UI_APPLY_WALLPAPER => {
                                st.config = AppConfig::load();
                                apply_active_mode(&mut st, &tx);
                            }
                            WM_UI_SET_SPEED => {
                                st.config = AppConfig::load();
                                let spd = st.config.playback_speed;
                                for slot in &mut st.slots {
                                    slot.player.set_playback_speed(spd);
                                }
                            }
                            WM_UI_SET_GRADE => {
                                st.config = AppConfig::load();
                                let (b, c, s) = (
                                    st.config.grade_brightness,
                                    st.config.grade_contrast,
                                    st.config.grade_saturation,
                                );
                                for slot in &st.slots {
                                    slot.player.set_color_grade(b, c, s);
                                }
                            }
                            WM_UI_SEEK => {
                                let secs = (wparam as f64) / 10.0;
                                for slot in &st.slots {
                                    slot.player.seek_to(secs);
                                }
                            }
                            WM_UI_SET_AUDIO => {
                                st.config = AppConfig::load();
                                let muted = !st.config.yt_stream_audio;
                                let vol = st.config.yt_stream_volume;
                                for slot in &mut st.slots {
                                    if slot
                                        .source_path
                                        .as_deref()
                                        .map(youtube::is_ytdlp_url)
                                        .unwrap_or(false)
                                    {
                                        slot.player.set_audio(muted, vol);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Ok(DaemonMsg::StreamReady(yt_url, stream_url)) => {
                    let muted = !st.config.yt_stream_audio;
                    let vol = st.config.yt_stream_volume;
                    for slot in &mut st.slots {
                        if slot.source_path.as_deref() == Some(yt_url.as_str()) {
                            slot.player.start(
                                &stream_url,
                                st.config.playback_speed,
                                muted,
                                vol,
                                st.config.grade_brightness,
                                st.config.grade_contrast,
                                st.config.grade_saturation,
                            );
                        }
                    }
                }
                Ok(DaemonMsg::GifReady(gif_path, mp4_path)) => {
                    for slot in &mut st.slots {
                        if slot.source_path.as_deref() == Some(gif_path.as_str()) {
                            slot.player.start(
                                &mp4_path,
                                st.config.playback_speed,
                                true,
                                0.0,
                                st.config.grade_brightness,
                                st.config.grade_contrast,
                                st.config.grade_saturation,
                            );
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }

            if let Some(slot) = st.slots.first() {
                if slot
                    .source_path
                    .as_deref()
                    .map(youtube::is_ytdlp_url)
                    .unwrap_or(false)
                {
                    let (cur, dur, paused) = slot.player.get_position();
                    let state_path = app_data_dir().join("playback_state.json");
                    let json = format!("{{\"cur\":{cur:.2},\"dur\":{dur:.2},\"paused\":{paused}}}");
                    let _ = std::fs::write(state_path, json);
                }
            }

            let should_pause = autopause::should_auto_pause_linux(
                st.config.auto_pause_fullscreen,
                st.config.auto_pause_battery,
            );
            if should_pause && !st.was_auto_paused {
                for slot in &mut st.slots {
                    slot.player.set_paused(true);
                }
                st.was_auto_paused = true;
            } else if !should_pause && st.was_auto_paused {
                for slot in &mut st.slots {
                    slot.player.set_paused(false);
                }
                st.was_auto_paused = false;
            }
        }

        let _ = std::fs::remove_file(&sock);
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--daemon") {
            run_daemon();
            return;
        }
        if args.iter().any(|a| a == "--quit") {
            if let Ok(mut s) = UnixStream::connect(daemon_sock_path()) {
                let _ = s.write_all(b"quit\n");
            }
            return;
        }
        if args.iter().any(|a| a == "--ui") {
            ui::run_ui();
            return;
        }

        // Default GUI launch: ensure background daemon is up, then open dashboard on main thread.
        if UnixStream::connect(daemon_sock_path()).is_err() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe)
                    .arg("--daemon")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                for _ in 0..10 {
                    std::thread::sleep(Duration::from_millis(80));
                    if UnixStream::connect(daemon_sock_path()).is_ok() {
                        break;
                    }
                }
            }
        }
        ui::run_ui();
    }
}

fn main() {
    #[cfg(windows)]
    win_app::run();
    #[cfg(not(windows))]
    linux_app::run();
}
