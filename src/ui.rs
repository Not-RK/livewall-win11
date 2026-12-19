use crate::config::{app_data_dir, downloads_dir, set_startup, AppConfig};
use crate::desktop::{enumerate_monitors, MonitorRect};
use crate::ffmpeg::{self, CompressEvent, VideoStats};
use crate::online::{
    download_video_with_progress, ensure_online_thumb_async, fetch_curated_store,
    fetch_livelyapp_page, fetch_motionbgs_page, fetch_wallpaperwaves_page, get_online_thumb_path,
    load_embedded_store, probe_remote_size_async, DownloadEvent, OnlineWallpaper,
};
use crate::updater::{self, UpdateInfo, CURRENT_VERSION};
use crate::youtube::{self, YoutubeMeta, DEFAULT_LOOP_LEN_SECS, MAX_DIRECT_DURATION_SECS};
use eframe::egui::{self, Color32, ColorImage, RichText, Rounding, Stroke, TextureHandle, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
#[cfg(windows)]
use windows::core::{w, PCWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{LPARAM, WPARAM};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

pub const WM_UI_PLAY_PAUSE: u32 = 0x8000 + 20;
pub const WM_UI_RELOAD_CONFIG: u32 = 0x8000 + 21;
pub const WM_UI_APPLY_WALLPAPER: u32 = 0x8000 + 22;
pub const WM_UI_SET_SPEED: u32 = 0x8000 + 23;
pub const WM_UI_SET_AUDIO: u32 = 0x8000 + 24;
pub const WM_UI_SEEK: u32 = 0x8000 + 25;
pub const WM_UI_SET_GRADE: u32 = 0x8000 + 26;

const SHADERS: [(&str, &str, Color32); 6] = [
    ("Nebula Drift", "Deep-space glowing orbs · Audio + Mouse", Color32::from_rgb(59, 130, 246)),
    ("Synthwave Grid", "Retro neon horizon · Audio + Mouse", Color32::from_rgb(236, 72, 153)),
    ("Aurora Pulse", "Northern lights waves · Audio + Mouse", Color32::from_rgb(16, 185, 129)),
    ("Cyber Matrix", "Glowing neon digital rain · Audio + Mouse", Color32::from_rgb(34, 197, 94)),
    ("Solar Eclipse", "Swirling plasma corona · Audio + Mouse", Color32::from_rgb(249, 115, 22)),
    ("Ocean Plasma", "Iridescent liquid waves · Audio + Mouse", Color32::from_rgb(6, 182, 212)),
];

#[derive(PartialEq, Clone, Copy)]
enum NavTab {
    Library,
    Discover,
    Youtube,
    Shaders,
    Settings,
}

#[derive(PartialEq, Clone, Copy)]
enum LibFilter {
    All,
    MyAdded,
    Downloaded,
    Favorites,
}

#[derive(PartialEq, Clone, Copy)]
enum OnlineSource {
    MyRepo,
    MotionBgs,
    WallpaperWaves,
    LivelyApp,
}

enum OnlineEvent {
    SearchDone(Result<Vec<OnlineWallpaper>, String>, bool),
}

enum YoutubeEvent {
    Meta(Result<YoutubeMeta, String>),
    Downloaded(Result<String, String>, bool),
    StreamChecked(String, Result<String, String>),
    YtdlpUpdated(Result<String, String>),
}

struct YoutubeImportState {
    meta: YoutubeMeta,
    trim_enabled: bool,
    start_secs: f64,
    len_secs: f64,
    compress: bool,
}

struct DownloadProgressState {
    title: String,
    downloaded: u64,
    total: Option<u64>,
    rx: Receiver<DownloadEvent>,
    cancel: Arc<AtomicBool>,
    apply_after: bool,
}

enum UpdateEvent {
    Checked(Result<Option<UpdateInfo>, String>),
    Installed(Result<(), String>),
}

struct CompressProgressState {
    orig_path: String,
    progress: f32,
    rx: Receiver<CompressEvent>,
    cancel: Arc<AtomicBool>,
}

fn notify_daemon(msg: u32, wparam: usize) {
    #[cfg(windows)]
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("DeskPresentTrayClass"), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, msg, WPARAM(wparam), LPARAM(0));
            }
        }
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        if let Ok(mut stream) = UnixStream::connect(crate::config::daemon_sock_path()) {
            let line = format!("{msg} {wparam}\n");
            let _ = stream.write_all(line.as_bytes());
        }
    }
}

fn open_dir_in_file_manager(path: &Path, select_file: bool) {
    #[cfg(windows)]
    {
        if select_file {
            let _ = Command::new("explorer")
                .arg(format!("/select,{}", path.to_string_lossy()))
                .spawn();
        } else {
            let _ = Command::new("explorer").arg(path).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let dir = if select_file && path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
}

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

pub fn run_ui() {
    let mut vp = egui::ViewportBuilder::default()
        .with_title("DeskPresent")
        .with_inner_size([1060.0, 680.0])
        .with_min_inner_size([740.0, 520.0]);
    if let Some(icon) = load_app_icon() {
        vp = vp.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport: vp,
        ..Default::default()
    };

    let _ = eframe::run_native(
        "DeskPresent",
        options,
        Box::new(|cc| Ok(Box::new(DeskPresentApp::new(cc)))),
    );
}

struct Palette {
    bg: Color32,
    rail_bg: Color32,
    card_bg: Color32,
    pill_bg: Color32,
    border: Color32,
    text: Color32,
    subtext: Color32,
    accent: Color32,
    accent_soft: Color32,
}

impl Palette {
    fn from_mode(dark: bool) -> Self {
        let accent = Color32::from_rgb(249, 115, 22); // DeskPresent Rust-orange
        if dark {
            Self {
                bg: Color32::from_rgb(16, 18, 24),
                rail_bg: Color32::from_rgb(22, 25, 33),
                card_bg: Color32::from_rgb(26, 30, 40),
                pill_bg: Color32::from_rgb(36, 41, 54),
                border: Color32::from_rgb(46, 52, 68),
                text: Color32::from_rgb(243, 244, 246),
                subtext: Color32::from_rgb(156, 163, 175),
                accent,
                accent_soft: Color32::from_rgba_unmultiplied(249, 115, 22, 42),
            }
        } else {
            Self {
                bg: Color32::from_rgb(228, 229, 234),
                rail_bg: Color32::from_rgb(243, 244, 247),
                card_bg: Color32::from_rgb(245, 246, 249),
                pill_bg: Color32::from_rgb(209, 213, 219),
                border: Color32::from_rgb(195, 200, 210),
                text: Color32::from_rgb(24, 24, 27),
                subtext: Color32::from_rgb(100, 110, 125),
                accent,
                accent_soft: Color32::from_rgba_unmultiplied(236, 72, 153, 45),
            }
        }
    }
}

struct DeskPresentApp {
    config: AppConfig,
    monitors: Vec<MonitorRect>,
    selected_monitor: usize,
    thumbs: HashMap<String, Option<TextureHandle>>,
    app_icon: Option<TextureHandle>,
    tab: NavTab,
    lib_filter: LibFilter,
    lib_search: String,
    search_query: String,
    direct_url: String,
    online_items: Vec<OnlineWallpaper>,
    online_busy: bool,
    online_source: OnlineSource,
    store_cat_filter: String,
    online_page: u32,
    downloading_id: Option<String>,
    online_rx: Option<Receiver<OnlineEvent>>,
    pending_compress_prompt: Option<(String, VideoStats)>,
    compress_state: Option<CompressProgressState>,
    download_state: Option<DownloadProgressState>,
    available_update: Option<UpdateInfo>,
    update_busy: bool,
    update_rx: Option<Receiver<UpdateEvent>>,
    update_msg: String,
    yt_busy: bool,
    yt_rx: Option<Receiver<YoutubeEvent>>,
    yt_modal: Option<YoutubeImportState>,
    yt_stream_url: String,
    yt_error: Option<String>,
    grade_brightness: f32,
    grade_contrast: f32,
    grade_saturation: f32,
    selected_item: Option<String>,
    selected_variants: HashMap<String, usize>,
    remote_sizes: HashMap<String, String>,
    size_requested: HashSet<String>,
    size_tx: mpsc::Sender<(String, String)>,
    size_rx: Receiver<(String, String)>,
    status_note: String,
}

impl DeskPresentApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut config = AppConfig::load();
        if config.scan_watched_folders() > 0 {
            config.save();
        }
        for p in &config.recent_wallpapers {
            ffmpeg::ensure_thumbnail_async(p.clone());
        }
        apply_visuals(&cc.egui_ctx, config.dark_mode);
        let monitors = enumerate_monitors();

        let (utx, urx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = utx.send(UpdateEvent::Checked(updater::check_for_update()));
        });

        let app_icon = image::load_from_memory(include_bytes!("../assets/icon.png"))
            .ok()
            .map(|img| {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                cc.egui_ctx
                    .load_texture("app_icon", color_img, egui::TextureOptions::LINEAR)
            });

        let selected_item = config.wallpaper_path.clone().or_else(|| config.recent_wallpapers.first().cloned());
        let (size_tx, size_rx) = mpsc::channel();

        Self {
            config,
            monitors,
            selected_monitor: 0,
            thumbs: HashMap::new(),
            app_icon,
            tab: NavTab::Library,
            lib_filter: LibFilter::All,
            lib_search: String::new(),
            search_query: String::new(),
            direct_url: String::new(),
            online_items: Vec::new(),
            online_busy: false,
            online_source: OnlineSource::MyRepo,
            store_cat_filter: "All".to_string(),
            online_page: 1,
            downloading_id: None,
            online_rx: None,
            pending_compress_prompt: None,
            compress_state: None,
            download_state: None,
            available_update: None,
            update_busy: false,
            update_rx: Some(urx),
            update_msg: format!("Version v{CURRENT_VERSION}"),
            yt_busy: false,
            yt_rx: None,
            yt_modal: None,
            yt_stream_url: String::new(),
            yt_error: None,
            grade_brightness: 0.0,
            grade_contrast: 1.0,
            grade_saturation: 1.0,
            selected_item,
            selected_variants: HashMap::new(),
            remote_sizes: HashMap::new(),
            size_requested: HashSet::new(),
            size_tx,
            size_rx,
            status_note: if crate::mpv::find_mpv().is_some() {
                if cfg!(windows) {
                    "mpv · d3d11va · 0ms Loop".to_string()
                } else {
                    "mpv · Wayland/X11 · 0ms Loop".to_string()
                }
            } else {
                if cfg!(windows) {
                    "DXGI · Media Foundation".to_string()
                } else {
                    "Install mpv / mpvpaper".to_string()
                }
            },
        }
    }

    fn apply_wallpaper(&mut self, path: String) {
        if ffmpeg::get_cached_path(&path).exists() {
            self.commit_apply_wallpaper(path);
            return;
        }
        if let Some(stats) = ffmpeg::probe_video_stats(&path) {
            if ffmpeg::needs_compression(&stats) {
                self.pending_compress_prompt = Some((path, stats));
                return;
            }
        }
        self.commit_apply_wallpaper(path);
    }

    fn commit_apply_wallpaper(&mut self, path: String) {
        self.config.service_enabled = true;
        self.config.active_shader = None;
        if self.config.per_monitor {
            if let Some(mon) = self.monitors.get(self.selected_monitor) {
                self.config
                    .monitor_wallpapers
                    .insert(mon.name.clone(), path.clone());
            }
        }
        self.config.wallpaper_path = Some(path.clone());
        self.config.add_recent(&path);
        ffmpeg::ensure_thumbnail_async(path.clone());
        self.config.save();
        notify_daemon(WM_UI_RELOAD_CONFIG, 0);
        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
        self.status_note = if crate::mpv::find_mpv().is_some() {
            if cfg!(windows) {
                "mpv · d3d11va · 0ms Loop".to_string()
            } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                "mpvpaper · Wayland · 0ms Loop".to_string()
            } else {
                "mpv · X11 · 0ms Loop".to_string()
            }
        } else if cfg!(windows) {
            "Media Foundation · iGPU".to_string()
        } else {
            "Install mpvpaper / mpv".to_string()
        };
    }

    fn step_wallpaper(&mut self, delta: isize) {
        let len = self.config.recent_wallpapers.len();
        if len == 0 {
            return;
        }
        let cur = self
            .config
            .wallpaper_path
            .as_deref()
            .and_then(|p| self.config.recent_wallpapers.iter().position(|x| x == p))
            .unwrap_or(0) as isize;
        let next = ((cur + delta).rem_euclid(len as isize)) as usize;
        if let Some(p) = self.config.recent_wallpapers.get(next).cloned() {
            self.apply_wallpaper(p);
        }
    }

    fn start_compression(&mut self, path: String) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        ffmpeg::compress_video_with_progress(path.clone(), tx, cancel.clone());
        self.compress_state = Some(CompressProgressState {
            orig_path: path,
            progress: 0.0,
            rx,
            cancel,
        });
    }

    fn apply_shader(&mut self, name: &str) {
        self.config.service_enabled = true;
        self.config.active_shader = Some(name.to_string());
        self.config.save();
        notify_daemon(WM_UI_RELOAD_CONFIG, 0);
        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
        self.status_note = if cfg!(windows) {
            format!("D3D11 Shader · {name}")
        } else {
            format!("GLSL Shader (mpv) · {name}")
        };
    }

    fn start_update_check(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.update_busy = true;
        self.update_msg = "Checking GitHub Releases...".to_string();
        std::thread::spawn(move || {
            let _ = tx.send(UpdateEvent::Checked(updater::check_for_update()));
        });
    }

    fn start_update_install(&mut self, url: String) {
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.update_busy = true;
        self.update_msg = "Downloading & installing update...".to_string();
        std::thread::spawn(move || {
            let _ = tx.send(UpdateEvent::Installed(updater::download_and_install_update(&url)));
        });
    }

    fn start_curated_store(&mut self) {
        self.online_source = OnlineSource::MyRepo;
        self.store_cat_filter = "All".to_string();
        self.online_items = load_embedded_store();
        self.status_note = format!("My Repo Store ({} wallpapers)", self.online_items.len());
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = false;
        std::thread::spawn(move || {
            let res = fetch_curated_store();
            let _ = tx.send(OnlineEvent::SearchDone(res, false));
        });
    }

    fn start_online_search(&mut self) {
        if self.online_source == OnlineSource::MyRepo {
            self.start_curated_store();
            return;
        }
        self.online_page = 1;
        let src = self.online_source;
        let q = self.search_query.clone();
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = match src {
            OnlineSource::MotionBgs => format!("Loading MotionBGs..."),
            OnlineSource::WallpaperWaves => format!("Loading WallpaperWaves..."),
            OnlineSource::LivelyApp => format!("Loading LivelyApp..."),
            OnlineSource::MyRepo => String::new(),
        };
        std::thread::spawn(move || {
            let res = match src {
                OnlineSource::MotionBgs => fetch_motionbgs_page(&q, 1),
                OnlineSource::WallpaperWaves => fetch_wallpaperwaves_page(&q, 1),
                OnlineSource::LivelyApp => fetch_livelyapp_page(&q, 1),
                OnlineSource::MyRepo => fetch_curated_store(),
            };
            let _ = tx.send(OnlineEvent::SearchDone(res, false));
        });
    }

    fn load_online_page(&mut self, page: u32) {
        if self.online_source == OnlineSource::MyRepo {
            return;
        }
        let page = page.max(1);
        self.online_page = page;
        let src = self.online_source;
        let q = self.search_query.clone();
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = format!("Loading page {page}...");
        std::thread::spawn(move || {
            let res = match src {
                OnlineSource::MotionBgs => fetch_motionbgs_page(&q, page),
                OnlineSource::WallpaperWaves => fetch_wallpaperwaves_page(&q, page),
                OnlineSource::LivelyApp => fetch_livelyapp_page(&q, page),
                OnlineSource::MyRepo => Ok(Vec::new()),
            };
            let _ = tx.send(OnlineEvent::SearchDone(res, false));
        });
    }

    fn start_online_download(&mut self, url: String, title: String, apply_after: bool) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.downloading_id = Some(title.clone());
        download_video_with_progress(url, title.clone(), tx, cancel.clone());
        self.download_state = Some(DownloadProgressState {
            title,
            downloaded: 0,
            total: None,
            rx,
            cancel,
            apply_after,
        });
    }

    fn get_or_load_thumb(&mut self, ctx: &egui::Context, video_path: &str) -> Option<TextureHandle> {
        if let Some(cached) = self.thumbs.get(video_path) {
            if cached.is_some() {
                return cached.clone();
            }
        }
        let thumb_file = ffmpeg::get_thumb_path(video_path);
        if thumb_file.exists() {
            if let Ok(img) = image::open(&thumb_file) {
                let rgb = img.to_rgb8();
                let size = [rgb.width() as usize, rgb.height() as usize];
                let color_img = ColorImage::from_rgb(size, rgb.as_raw());
                let tex = ctx.load_texture(video_path, color_img, egui::TextureOptions::LINEAR);
                self.thumbs.insert(video_path.to_string(), Some(tex.clone()));
                return Some(tex);
            }
        } else {
            ffmpeg::ensure_thumbnail_async(video_path.to_string());
        }
        None
    }

    fn get_or_load_online_thumb(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        thumb_url: &str,
        mp4_url: &str,
    ) -> Option<TextureHandle> {
        let key = format!("online:{id}");
        if let Some(cached) = self.thumbs.get(&key) {
            if cached.is_some() {
                return cached.clone();
            }
        }
        let thumb_file = get_online_thumb_path(id);
        if thumb_file.exists() {
            if let Ok(reader) = image::ImageReader::open(&thumb_file) {
                if let Ok(guessed) = reader.with_guessed_format() {
                    if let Ok(img) = guessed.decode() {
                        let rgb = img.to_rgb8();
                        let size = [rgb.width() as usize, rgb.height() as usize];
                        let color_img = ColorImage::from_rgb(size, rgb.as_raw());
                        let tex = ctx.load_texture(&key, color_img, egui::TextureOptions::LINEAR);
                        self.thumbs.insert(key, Some(tex.clone()));
                        return Some(tex);
                    }
                }
            }
        } else {
            if !thumb_url.is_empty() {
                ensure_online_thumb_async(id.to_string(), thumb_url.to_string());
            } else if !mp4_url.is_empty() {
                ffmpeg::ensure_remote_thumb_async(mp4_url.to_string(), thumb_file);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        None
    }
}

fn apply_visuals(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let pal = Palette::from_mode(dark);
    visuals.panel_fill = pal.bg;
    visuals.window_fill = pal.bg;
    visuals.widgets.inactive.bg_fill = pal.pill_bg;
    visuals.widgets.inactive.rounding = Rounding::same(10.0);
    visuals.widgets.hovered.rounding = Rounding::same(10.0);
    visuals.widgets.active.bg_fill = pal.accent;
    visuals.widgets.active.rounding = Rounding::same(10.0);
    ctx.set_visuals(visuals);
}

impl eframe::App for DeskPresentApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let pal = Palette::from_mode(self.config.dark_mode);

        // Poll update events
        if let Some(ref rx) = self.update_rx {
            if let Ok(ev) = rx.try_recv() {
                self.update_busy = false;
                self.update_rx = None;
                match ev {
                    UpdateEvent::Checked(Ok(Some(info))) => {
                        self.update_msg = format!("New update {} available!", info.version);
                        self.available_update = Some(info);
                    }
                    UpdateEvent::Checked(Ok(None)) => {
                        self.update_msg = format!("You are up to date (v{CURRENT_VERSION})");
                    }
                    UpdateEvent::Checked(Err(e)) => self.update_msg = e,
                    UpdateEvent::Installed(Ok(())) => {
                        std::process::exit(0);
                    }
                    UpdateEvent::Installed(Err(e)) => self.update_msg = e,
                }
            }
        }

        // Poll online search events
        if self.online_busy || self.update_busy || self.yt_busy || self.download_state.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else if self.tab == NavTab::Youtube {
            ctx.request_repaint_after(std::time::Duration::from_millis(450));
        }
        if let Some(ref rx) = self.yt_rx {
            if let Ok(ev) = rx.try_recv() {
                self.yt_busy = false;
                self.yt_rx = None;
                match ev {
                    YoutubeEvent::Meta(Ok(meta)) => {
                        self.yt_error = None;
                        let long = meta.duration_secs > MAX_DIRECT_DURATION_SECS;
                        let len_secs = if long {
                            DEFAULT_LOOP_LEN_SECS
                        } else {
                            meta.duration_secs.max(1.0)
                        };
                        let start_secs = if long { meta.suggested_start_secs } else { 0.0 };
                        self.yt_modal = Some(YoutubeImportState {
                            meta,
                            trim_enabled: long,
                            start_secs,
                            len_secs,
                            compress: true,
                        });
                        self.status_note = "Stream metadata ready".to_string();
                    }
                    YoutubeEvent::Meta(Err(e)) => {
                        self.yt_error = Some(e.clone());
                        self.status_note = e;
                    }
                    YoutubeEvent::Downloaded(Ok(path), apply_after) => {
                        self.yt_error = None;
                        self.config.add_recent(&path);
                        self.config.save();
                        ffmpeg::ensure_thumbnail_async(path.clone());
                        if apply_after {
                            self.commit_apply_wallpaper(path);
                        } else {
                            self.status_note = "Saved wallpaper to Library".to_string();
                        }
                    }
                    YoutubeEvent::Downloaded(Err(e), _) => {
                        self.yt_error = Some(e.clone());
                        self.status_note = e;
                    }
                    YoutubeEvent::StreamChecked(orig_url, Ok(_stream_url)) => {
                        self.yt_error = None;
                        self.selected_item = Some(orig_url.clone());
                        self.commit_apply_wallpaper(orig_url);
                        self.status_note = "Streaming live wallpaper".to_string();
                    }
                    YoutubeEvent::StreamChecked(_, Err(e)) => {
                        self.yt_error = Some(e.clone());
                        self.status_note = "Stream failed — see Web Stream tab".to_string();
                    }
                    YoutubeEvent::YtdlpUpdated(Ok(ver)) => {
                        self.yt_error = None;
                        self.status_note = format!("yt-dlp updated to {ver}");
                    }
                    YoutubeEvent::YtdlpUpdated(Err(e)) => {
                        self.yt_error = Some(e.clone());
                        self.status_note = e;
                    }
                }
            }
        }
        while let Ok((u, sz)) = self.size_rx.try_recv() {
            self.remote_sizes.insert(u, sz);
        }
        if let Some(ref rx) = self.online_rx {
            if let Ok(ev) = rx.try_recv() {
                self.online_busy = false;
                self.online_rx = None;
                match ev {
                    OnlineEvent::SearchDone(Ok(items), append) => {
                        if append {
                            for item in items {
                                if !self.online_items.iter().any(|x| x.id == item.id) {
                                    self.online_items.push(item);
                                }
                            }
                        } else {
                            self.online_items = items;
                        }
                        self.status_note = format!("Loaded {} wallpaper(s)", self.online_items.len());
                    }
                    OnlineEvent::SearchDone(Err(e), _) => self.status_note = e,
                }
            }
        }

        // Poll download progress events
        let mut dl_finished: Option<(Result<String, String>, bool)> = None;
        if let Some(ref mut ds) = self.download_state {
            while let Ok(ev) = ds.rx.try_recv() {
                match ev {
                    DownloadEvent::Progress { downloaded, total } => {
                        ds.downloaded = downloaded;
                        ds.total = total;
                    }
                    DownloadEvent::Done(res) => {
                        dl_finished = Some((res, ds.apply_after));
                    }
                }
            }
        }
        if let Some((res, apply_after)) = dl_finished {
            self.download_state = None;
            self.downloading_id = None;
            match res {
                Ok(path) => {
                    if apply_after {
                        self.apply_wallpaper(path);
                        self.tab = NavTab::Library;
                    } else {
                        self.config.add_recent(&path);
                        ffmpeg::ensure_thumbnail_async(path.clone());
                        self.config.save();
                        self.status_note = "Saved to Downloaded".to_string();
                    }
                }
                Err(e) => self.status_note = e,
            }
        }

        // Poll compression events
        let mut finished_path: Option<Result<String, String>> = None;
        if let Some(ref mut cs) = self.compress_state {
            while let Ok(ev) = cs.rx.try_recv() {
                match ev {
                    CompressEvent::Progress(p) => cs.progress = p,
                    CompressEvent::Done(res) => finished_path = Some(res),
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        if let Some(res) = finished_path {
            let orig = self.compress_state.take().map(|c| c.orig_path);
            if let Ok(out_path) = res {
                if out_path.ends_with("_grade.mp4") {
                    self.commit_apply_wallpaper(out_path);
                } else if let Some(p) = orig {
                    self.commit_apply_wallpaper(p);
                }
            } else if let Err(e) = res {
                self.status_note = e;
            }
        }

        // Modals (Compression Prompt & Progress)
        self.draw_modals(ctx, &pal);

        // 1. Top Toolbar (Wallpaper Engine Classic Style)
        egui::TopBottomPanel::top("we_toolbar")
            .frame(
                egui::Frame::none()
                    .fill(pal.rail_bg)
                    .stroke(Stroke::new(1.0, pal.border))
                    .inner_margin(egui::Margin::symmetric(14.0, 9.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(ref ic) = self.app_icon {
                        ui.add(egui::Image::new(ic).fit_to_exact_size(Vec2::new(22.0, 22.0)).rounding(5.0));
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new("DeskPresent").size(17.5).strong().color(pal.text));
                    ui.add_space(10.0);

                    for (t, lbl) in [
                        (NavTab::Library, "Installed"),
                        (NavTab::Discover, "Discover"),
                        (NavTab::Youtube, "Web Stream"),
                        (NavTab::Shaders, "Shaders"),
                        (NavTab::Settings, "Settings"),
                    ] {
                        let active = self.tab == t;
                        let btn = egui::Button::new(
                            RichText::new(lbl)
                                .size(12.0)
                                .strong()
                                .color(if active { Color32::WHITE } else { pal.text }),
                        )
                        .fill(if active { pal.accent } else { pal.pill_bg })
                        .min_size(Vec2::new(66.0, 28.0))
                        .rounding(8.0);
                        if ui.add(btn).clicked() {
                            self.tab = t;
                            if t == NavTab::Discover && self.online_items.is_empty() && !self.online_busy {
                                self.start_online_search();
                            }
                        }
                    }

                    if let Some(upd) = self.available_update.clone() {
                        if ui
                            .add_enabled(
                                !self.update_busy,
                                egui::Button::new(
                                    RichText::new(format!("Update {}", upd.version))
                                        .size(11.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(16, 185, 129))
                                .min_size(Vec2::new(82.0, 28.0))
                                .rounding(8.0),
                            )
                            .clicked()
                        {
                            self.start_update_install(upd.setup_url);
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let svc_on = self.config.service_enabled;
                        let svc_btn = egui::Button::new(
                            RichText::new(if svc_on { "Live: ON" } else { "Live: OFF" })
                                .size(12.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(if svc_on {
                            Color32::from_rgb(16, 185, 129)
                        } else {
                            Color32::from_rgb(100, 116, 139)
                        })
                        .min_size(Vec2::new(78.0, 28.0))
                        .rounding(8.0);
                        if ui
                            .add(svc_btn)
                            .on_hover_text("Turn Live Wallpaper Service ON / OFF (frees 100% GPU & RAM when OFF)")
                            .clicked()
                        {
                            self.config.service_enabled = !svc_on;
                            self.config.save();
                            notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                            notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
                            self.status_note = if self.config.service_enabled {
                                "Live Wallpaper Service: ON".to_string()
                            } else {
                                "Live Wallpaper Service: OFF (Idle)".to_string()
                            };
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("+ Folder").size(12.0).color(pal.text))
                                    .fill(pal.pill_bg)
                                    .min_size(Vec2::new(78.0, 28.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                let added = self.config.add_folder_and_scan(&folder);
                                self.config.save();
                                for p in &self.config.recent_wallpapers {
                                    ffmpeg::ensure_thumbnail_async(p.clone());
                                }
                                self.tab = NavTab::Library;
                                self.status_note = format!("Added {added} wallpaper(s)");
                            }
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("+ Import").size(12.0).strong().color(Color32::WHITE))
                                    .fill(Color32::from_rgb(56, 189, 248))
                                    .min_size(Vec2::new(78.0, 28.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            if let Some(file) = rfd::FileDialog::new()
                                .add_filter("Animated Wallpapers", &["mp4", "mkv", "webm", "mov", "gif", "m4v", "avi", "wmv"])
                                .pick_file()
                            {
                                let p = file.to_string_lossy().into_owned();
                                self.selected_item = Some(p.clone());
                                self.apply_wallpaper(p);
                            }
                        }
                    });
                });
            });

        // 2. Right Properties Panel (Only in Installed / Library section)
        if self.tab == NavTab::Library {
            egui::SidePanel::right("we_properties")
                .resizable(false)
                .exact_width(288.0)
                .frame(
                    egui::Frame::none()
                        .fill(pal.rail_bg)
                        .stroke(Stroke::new(1.0, pal.border))
                        .inner_margin(egui::Margin::same(14.0)),
                )
                .show(ctx, |ui| {
                ui.label(RichText::new("Properties").size(14.5).strong().color(pal.text));
                ui.add_space(6.0);

                let preview_path = self
                    .selected_item
                    .clone()
                    .or_else(|| self.config.wallpaper_path.clone());
                let scroll_h = (ui.available_height() - 108.0).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("we_props_scroll")
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                let pw = ui.available_width();
                let ph = (pw * 9.0 / 16.0).max(115.0);

                if let Some(ref p) = preview_path {
                    if let Some(tex) = self.get_or_load_thumb(ctx, p) {
                        ui.add(egui::Image::new(&tex).fit_to_exact_size(Vec2::new(pw, ph)).rounding(10.0));
                    } else {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(pw, ph), egui::Sense::hover());
                        ui.painter().rect_filled(r, 10.0, pal.pill_bg);
                    }
                    ui.add_space(8.0);
                    let title = if youtube::is_ytdlp_url(p) {
                        "Web Live Stream".to_string()
                    } else {
                        Path::new(p)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| p.clone())
                    };
                    let short: String = if title.chars().count() > 32 {
                        format!("{}...", title.chars().take(29).collect::<String>())
                    } else {
                        title
                    };
                    ui.label(RichText::new(short).size(13.0).strong().color(pal.text));
                    let is_active = self.config.active_shader.is_none()
                        && self.config.wallpaper_path.as_deref() == Some(p.as_str());
                    ui.label(
                        RichText::new(if is_active {
                            if crate::mpv::find_mpv().is_some() {
                                "ACTIVE · mpv · 0ms Loop"
                            } else {
                                "ACTIVE · DXGI · Smooth Loop"
                            }
                        } else if youtube::is_ytdlp_url(p) {
                            "STREAM · 0 MB Disk"
                        } else {
                            "Ready to Apply"
                        })
                        .size(11.0)
                        .color(if is_active { Color32::from_rgb(56, 189, 248) } else { pal.subtext }),
                    );
                } else {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(pw, ph), egui::Sense::hover());
                    ui.painter().rect_filled(r, 10.0, pal.pill_bg);
                    ui.add_space(8.0);
                    ui.label(RichText::new(self.config.active_shader.as_deref().unwrap_or("No Wallpaper Selected")).size(13.0).strong().color(pal.text));
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                // Display Selector
                ui.label(RichText::new("Display").size(11.5).color(pal.subtext));
                ui.horizontal_wrapped(|ui| {
                    let all_disp = !self.config.per_monitor;
                    if ui.add(egui::Button::new(RichText::new("All").size(11.5).color(if all_disp { Color32::WHITE } else { pal.text })).fill(if all_disp { pal.accent } else { pal.pill_bg }).rounding(6.0)).clicked() {
                        self.config.per_monitor = false;
                        self.config.save();
                        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
                    }
                    for (idx, _) in self.monitors.iter().enumerate() {
                        let act = self.config.per_monitor && self.selected_monitor == idx;
                        if ui.add(egui::Button::new(RichText::new(format!("Monitor {}", idx + 1)).size(11.5).color(if act { Color32::WHITE } else { pal.text })).fill(if act { pal.accent } else { pal.pill_bg }).rounding(6.0)).clicked() {
                            self.config.per_monitor = true;
                            self.selected_monitor = idx;
                            self.config.save();
                        }
                    }
                });

                ui.add_space(10.0);
                // Playback Speed Slider
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Playback Speed").size(12.0).color(pal.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{:.2}x", self.config.playback_speed)).size(11.5).strong().color(Color32::from_rgb(56, 189, 248)));
                    });
                });
                let mut spd = self.config.playback_speed;
                if ui.add(egui::Slider::new(&mut spd, 0.25..=2.0).step_by(0.05).show_value(false)).changed() {
                    self.config.playback_speed = spd;
                    self.config.save();
                    notify_daemon(WM_UI_SET_SPEED, 0);
                }

                ui.add_space(10.0);
                let mut changed = false;
                changed |= toggle_row(ui, "Auto-Pause Fullscreen", &mut self.config.auto_pause_fullscreen, &pal);
                ui.add_space(6.0);
                changed |= toggle_row(ui, "Auto-Pause Battery", &mut self.config.auto_pause_battery, &pal);
                if changed {
                    self.config.save();
                    notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                let has_mpv = crate::mpv::find_mpv().is_some();
                ui.label(
                    RichText::new(if has_mpv {
                        "Color Grading (Live mpv)"
                    } else {
                        "Color Grading (FFmpeg)"
                    })
                    .size(12.5)
                    .strong()
                    .color(pal.text),
                );
                ui.add_space(4.0);
                let mut grade_changed = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Brightness").size(11.5).color(pal.subtext));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{:+.2}", self.grade_brightness)).size(11.0).color(pal.text));
                    });
                });
                grade_changed |= ui.add(egui::Slider::new(&mut self.grade_brightness, -0.4..=0.4).step_by(0.02).show_value(false)).changed();

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Contrast").size(11.5).color(pal.subtext));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{:.2}x", self.grade_contrast)).size(11.0).color(pal.text));
                    });
                });
                grade_changed |= ui.add(egui::Slider::new(&mut self.grade_contrast, 0.5..=1.8).step_by(0.05).show_value(false)).changed();

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Saturation").size(11.5).color(pal.subtext));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{:.2}x", self.grade_saturation)).size(11.0).color(pal.text));
                    });
                });
                grade_changed |= ui.add(egui::Slider::new(&mut self.grade_saturation, 0.0..=2.0).step_by(0.05).show_value(false)).changed();

                if grade_changed && has_mpv {
                    self.config.grade_brightness = self.grade_brightness;
                    self.config.grade_contrast = self.grade_contrast;
                    self.config.grade_saturation = self.grade_saturation;
                    self.config.save();
                    notify_daemon(WM_UI_SET_GRADE, 0);
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if !has_mpv {
                        let can_grade = preview_path.as_deref().map(|p| !youtube::is_ytdlp_url(p)).unwrap_or(false)
                            && self.compress_state.is_none();
                        if ui
                            .add_enabled(
                                can_grade,
                                egui::Button::new(RichText::new("Apply Grade").size(11.5).color(Color32::WHITE).strong())
                                    .fill(Color32::from_rgb(56, 189, 248))
                                    .min_size(Vec2::new(150.0, 28.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            if let Some(p) = preview_path.clone() {
                                let (tx, rx) = mpsc::channel();
                                let cancel = Arc::new(AtomicBool::new(false));
                                ffmpeg::apply_color_grade_with_progress(
                                    p.clone(),
                                    self.grade_brightness,
                                    self.grade_contrast,
                                    self.grade_saturation,
                                    tx,
                                    cancel.clone(),
                                );
                                self.compress_state = Some(CompressProgressState {
                                    orig_path: p,
                                    progress: 0.0,
                                    rx,
                                    cancel,
                                });
                            }
                        }
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Reset Grade").size(11.5))
                                .fill(pal.pill_bg)
                                .min_size(Vec2::new(if has_mpv { ui.available_width() } else { 72.0 }, 28.0))
                                .rounding(8.0),
                        )
                        .clicked()
                    {
                        self.grade_brightness = 0.0;
                        self.grade_contrast = 1.0;
                        self.grade_saturation = 1.0;
                        if has_mpv {
                            self.config.grade_brightness = 0.0;
                            self.config.grade_contrast = 1.0;
                            self.config.grade_saturation = 1.0;
                            self.config.save();
                            notify_daemon(WM_UI_SET_GRADE, 0);
                        }
                    }
                });
                ui.add_space(6.0);
                }); // end ScrollArea

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                if let Some(p) = preview_path.clone() {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Apply Wallpaper").size(13.0).strong().color(Color32::WHITE))
                                .fill(pal.accent)
                                .min_size(Vec2::new(ui.available_width(), 34.0))
                                .rounding(10.0),
                        )
                        .clicked()
                    {
                        self.apply_wallpaper(p);
                    }
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new("|<").min_size(Vec2::new(36.0, 28.0)).rounding(8.0).fill(pal.pill_bg)).clicked() {
                        self.step_wallpaper(-1);
                    }
                    let mid_w = (ui.available_width() - 44.0).max(90.0);
                    if ui.add(egui::Button::new("Play / Pause").min_size(Vec2::new(mid_w, 28.0)).rounding(8.0).fill(pal.pill_bg)).clicked() {
                        notify_daemon(WM_UI_PLAY_PAUSE, 0);
                    }
                    if ui.add(egui::Button::new(">|").min_size(Vec2::new(36.0, 28.0)).rounding(8.0).fill(pal.pill_bg)).clicked() {
                        self.step_wallpaper(1);
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new(&self.status_note).size(10.5).color(pal.subtext));
            });
        }

        // 3. Main Content Area (70% Grid / Views)
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg).inner_margin(egui::Margin::same(14.0)))
            .show(ctx, |ui| match self.tab {
                NavTab::Library => self.draw_library_view(ctx, ui, &pal),
                NavTab::Discover => self.draw_discover_view(ctx, ui, &pal),
                NavTab::Youtube => self.draw_youtube_view(ui, &pal),
                NavTab::Shaders => self.draw_shaders_view(ui, &pal),
                NavTab::Settings => self.draw_settings_view(ctx, ui, &pal),
            });
    }
}

impl DeskPresentApp {
    fn draw_modals(&mut self, ctx: &egui::Context, pal: &Palette) {
        if let Some((path, stats)) = self.pending_compress_prompt.clone() {
            let mut action: Option<u8> = None;
            egui::Window::new("Optimize Video for Screen Size?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(pal.card_bg)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .rounding(14.0)
                        .inner_margin(18.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(
                        RichText::new(format!(
                            "This video is {}p ({:.1} MB). Compressing to 1080p saves RAM & iGPU power.",
                            stats.height, stats.size_mb
                        ))
                        .size(13.0)
                        .color(pal.text),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Video compression takes some time. Wallpaper applies once finished.")
                            .size(12.0)
                            .color(pal.subtext),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Yes, Compress & Apply").color(Color32::WHITE).strong())
                                    .fill(pal.accent)
                                    .min_size(Vec2::new(160.0, 32.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            action = Some(1);
                        }
                        if ui
                            .add(egui::Button::new("No, Apply Original").min_size(Vec2::new(135.0, 32.0)).rounding(8.0))
                            .clicked()
                        {
                            action = Some(2);
                        }
                        if ui.add(egui::Button::new("Cancel").min_size(Vec2::new(80.0, 32.0)).rounding(8.0)).clicked() {
                            action = Some(3);
                        }
                    });
                });
            match action {
                Some(1) => {
                    self.pending_compress_prompt = None;
                    self.start_compression(path);
                }
                Some(2) => {
                    self.pending_compress_prompt = None;
                    self.commit_apply_wallpaper(path);
                }
                Some(3) => self.pending_compress_prompt = None,
                _ => {}
            }
        }

        if let Some(ref cs) = self.compress_state {
            let mut do_cancel = false;
            egui::Window::new("Compressing Video...")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(pal.card_bg)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .rounding(14.0)
                        .inner_margin(18.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new("Video compression takes some time — please wait...").size(13.0).color(pal.text));
                    ui.add_space(10.0);
                    ui.add(egui::ProgressBar::new(cs.progress).show_percentage().animate(true).desired_height(16.0).rounding(8.0));
                    ui.add_space(12.0);
                    if ui.add(egui::Button::new("Cancel Compression").rounding(8.0).min_size(Vec2::new(140.0, 30.0))).clicked() {
                        do_cancel = true;
                    }
                });
            if do_cancel {
                cs.cancel.store(true, Ordering::Relaxed);
            }
        }

        if let Some(ref ds) = self.download_state {
            let mut do_cancel = false;
            egui::Window::new("Downloading Wallpaper...")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(pal.card_bg)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .rounding(14.0)
                        .inner_margin(18.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(RichText::new(&ds.title).size(13.5).strong().color(pal.text));
                    ui.add_space(6.0);
                    let dl_mb = ds.downloaded as f64 / (1024.0 * 1024.0);
                    let (pct, info_txt) = if let Some(tot) = ds.total.filter(|&t| t > 0) {
                        let tot_mb = tot as f64 / (1024.0 * 1024.0);
                        let rem_mb = (tot.saturating_sub(ds.downloaded)) as f64 / (1024.0 * 1024.0);
                        let p = (ds.downloaded as f32 / tot as f32).clamp(0.0, 1.0);
                        (
                            p,
                            format!("{dl_mb:.2} MB / {tot_mb:.2} MB  ·  {rem_mb:.2} MB remaining"),
                        )
                    } else {
                        (0.0, format!("{dl_mb:.2} MB downloaded..."))
                    };
                    ui.label(RichText::new(info_txt).size(12.5).color(pal.subtext));
                    ui.add_space(10.0);
                    ui.add(
                        egui::ProgressBar::new(pct)
                            .show_percentage()
                            .animate(true)
                            .desired_height(16.0)
                            .rounding(8.0),
                    );
                    ui.add_space(12.0);
                    if ui
                        .add(
                            egui::Button::new("Cancel Download")
                                .rounding(8.0)
                                .min_size(Vec2::new(140.0, 30.0)),
                        )
                        .clicked()
                    {
                        do_cancel = true;
                    }
                });
            if do_cancel {
                ds.cancel.store(true, Ordering::Relaxed);
            }
        }

        if let Some(mut yt) = self.yt_modal.take() {
            let mut close = false;
            let mut start_dl: Option<bool> = None;
            egui::Window::new("YouTube Live Wallpaper")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(pal.card_bg)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .rounding(14.0)
                        .inner_margin(18.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(RichText::new(&yt.meta.title).size(14.0).strong().color(pal.text));
                    let mins = (yt.meta.duration_secs / 60.0).floor() as u32;
                    let secs = (yt.meta.duration_secs % 60.0).round() as u32;
                    ui.label(
                        RichText::new(format!("Duration: {mins:02}:{secs:02}"))
                            .size(12.0)
                            .color(pal.subtext),
                    );
                    ui.add_space(8.0);
                    if yt.meta.duration_secs > MAX_DIRECT_DURATION_SECS {
                        ui.label(
                            RichText::new(format!(
                                "Exceeds {MAX_DIRECT_DURATION_SECS:.0}s live-wallpaper limit — trim a short loopable segment:"
                            ))
                            .size(12.5)
                            .color(pal.accent),
                        );
                        ui.add_space(6.0);
                    }
                    ui.checkbox(&mut yt.trim_enabled, "Trim short loop segment (fast partial download)");
                    if yt.trim_enabled {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Start (s):").size(12.0).color(pal.subtext));
                            let max_s = (yt.meta.duration_secs - 5.0).max(0.0);
                            ui.add(egui::DragValue::new(&mut yt.start_secs).range(0.0..=max_s).speed(1.0));
                            ui.add_space(8.0);
                            ui.label(RichText::new("Length:").size(12.0).color(pal.subtext));
                            for len in [15.0_f64, 25.0, 30.0] {
                                let active = (yt.len_secs - len).abs() < 0.5;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!("{len:.0}s"))
                                                .size(11.5)
                                                .color(if active { Color32::WHITE } else { pal.text }),
                                        )
                                        .fill(if active { pal.accent } else { pal.pill_bg })
                                        .rounding(8.0),
                                    )
                                    .clicked()
                                {
                                    yt.len_secs = len;
                                }
                            }
                        });
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if yt.meta.has_heatmap {
                                        "Auto-Pick Best Loop (Most Replayed)"
                                    } else {
                                        "Auto-Pick Best Loop (Skip Intro)"
                                    })
                                    .size(11.5),
                                )
                                .fill(pal.pill_bg)
                                .rounding(8.0),
                            )
                            .clicked()
                        {
                            yt.start_secs = yt.meta.suggested_start_secs;
                            yt.len_secs = DEFAULT_LOOP_LEN_SECS;
                        }
                    }
                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut yt.compress,
                        "Optimize for Live Wallpaper (1080p · 30fps · Smooth Loop)",
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Download & Apply").color(Color32::WHITE))
                                    .fill(pal.accent)
                                    .rounding(8.0)
                                    .min_size(Vec2::new(140.0, 32.0)),
                            )
                            .clicked()
                        {
                            start_dl = Some(true);
                        }
                        if ui
                            .add(
                                egui::Button::new("Download Only")
                                    .fill(pal.pill_bg)
                                    .rounding(8.0)
                                    .min_size(Vec2::new(115.0, 32.0)),
                            )
                            .clicked()
                        {
                            start_dl = Some(false);
                        }
                        if ui
                            .add(
                                egui::Button::new("Cancel")
                                    .fill(pal.pill_bg)
                                    .rounding(8.0)
                                    .min_size(Vec2::new(80.0, 32.0)),
                            )
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            if let Some(apply_after) = start_dl {
                let trim = if yt.trim_enabled {
                    let end = (yt.start_secs + yt.len_secs).min(yt.meta.duration_secs.max(yt.start_secs + 1.0));
                    Some((yt.start_secs, end))
                } else {
                    None
                };
                let url = yt.meta.url.clone();
                let title = yt.meta.title.clone();
                let compress = yt.compress;
                let cookies = self.config.ytdlp_cookies_browser.clone();
                let (tx, rx) = mpsc::channel();
                self.yt_rx = Some(rx);
                self.yt_busy = true;
                self.yt_error = None;
                self.status_note = if compress {
                    "Downloading & optimizing loop...".to_string()
                } else {
                    "Downloading video...".to_string()
                };
                std::thread::spawn(move || {
                    let res = youtube::download_youtube_segment(&url, &title, trim, compress, &cookies);
                    let _ = tx.send(YoutubeEvent::Downloaded(res, apply_after));
                });
            } else if !close {
                self.yt_modal = Some(yt);
            }
        }
    }

    fn draw_library_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &Palette) {
        let dl_dir = downloads_dir().to_string_lossy().to_lowercase();
        let all = self.config.recent_wallpapers.clone();
        let cnt_all = all.len();
        let cnt_dl = all.iter().filter(|p| p.to_lowercase().starts_with(&dl_dir)).count();
        let cnt_added = cnt_all - cnt_dl;
        let cnt_fav = all.iter().filter(|p| self.config.is_favorite(p)).count();

        // Search Bar + Refresh
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.lib_search)
                    .desired_width((ui.available_width() - 95.0).max(200.0))
                    .hint_text("Search wallpapers by name..."),
            );
            if ui.add(egui::Button::new("Refresh").fill(pal.pill_bg).min_size(Vec2::new(80.0, 26.0)).rounding(13.0)).clicked() {
                if self.config.scan_watched_folders() > 0 {
                    self.config.save();
                }
            }
        });
        ui.add_space(8.0);

        // Filter Pills Row
        ui.horizontal_wrapped(|ui| {
            for (f, lbl) in [
                (LibFilter::All, format!("All ({cnt_all})")),
                (LibFilter::MyAdded, format!("My Added ({cnt_added})")),
                (LibFilter::Downloaded, format!("Downloaded ({cnt_dl})")),
                (LibFilter::Favorites, format!("Favorites ({cnt_fav})")),
            ] {
                let active = self.lib_filter == f;
                let btn = egui::Button::new(
                    RichText::new(lbl)
                        .size(12.0)
                        .strong()
                        .color(if active { Color32::WHITE } else { pal.text }),
                )
                .fill(if active { pal.accent } else { pal.pill_bg })
                .rounding(14.0)
                .min_size(Vec2::new(84.0, 26.0));
                if ui.add(btn).clicked() {
                    self.lib_filter = f;
                }
            }
            if ui.add(egui::Button::new("Open Folder").fill(pal.pill_bg).rounding(14.0).min_size(Vec2::new(92.0, 26.0))).clicked() {
                open_dir_in_file_manager(&downloads_dir(), false);
            }
        });
        ui.add_space(8.0);

        // Target Display Pills
        ui.horizontal(|ui| {
            ui.label(RichText::new("Target Display:").size(12.0).color(pal.subtext));
            let all_disp = !self.config.per_monitor;
            if ui
                .add(
                    egui::Button::new(RichText::new("All Displays").size(11.5).color(if all_disp { Color32::WHITE } else { pal.text }))
                        .fill(if all_disp { pal.accent } else { pal.pill_bg })
                        .rounding(12.0),
                )
                .clicked()
            {
                self.config.per_monitor = false;
                self.config.save();
                notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
            }
            for (idx, _m) in self.monitors.iter().enumerate() {
                let active = self.config.per_monitor && self.selected_monitor == idx;
                if ui
                    .add(
                        egui::Button::new(RichText::new(format!("Display {}", idx + 1)).size(11.5).color(if active { Color32::WHITE } else { pal.text }))
                            .fill(if active { pal.accent } else { pal.pill_bg })
                            .rounding(12.0),
                    )
                    .clicked()
                {
                    self.config.per_monitor = true;
                    self.selected_monitor = idx;
                    self.config.save();
                    notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                    notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
                }
            }
        });
        ui.add_space(12.0);

        // Filtered Wallpapers Grid (3-4 columns responsive)
        let q = self.lib_search.trim().to_lowercase();
        let filtered: Vec<String> = all
            .into_iter()
            .filter(|p| match self.lib_filter {
                LibFilter::All => true,
                LibFilter::MyAdded => !p.to_lowercase().starts_with(&dl_dir),
                LibFilter::Downloaded => p.to_lowercase().starts_with(&dl_dir),
                LibFilter::Favorites => self.config.is_favorite(p),
            })
            .filter(|p| q.is_empty() || p.to_lowercase().contains(&q))
            .collect();

        if filtered.is_empty() {
            ui.label(RichText::new("No wallpapers match. Use '+ Add Video', '+ Add Folder', or 'Explore'.").color(pal.subtext));
            return;
        }

        let cols_count = ((ui.available_width() / 215.0).floor() as usize).clamp(2, 4);
        let mut to_select: Option<String> = None;
        let mut to_apply: Option<String> = None;
        let mut to_fav: Option<String> = None;
        let mut to_del: Option<String> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for chunk in filtered.chunks(cols_count) {
                ui.columns(cols_count, |cols| {
                    for (i, path) in chunk.iter().enumerate() {
                        let is_active = self.config.active_shader.is_none()
                            && self.config.wallpaper_path.as_deref() == Some(path.as_str());
                        let is_sel = self.selected_item.as_deref() == Some(path.as_str());
                        let is_fav = self.config.is_favorite(path);
                        let tex = self.get_or_load_thumb(ctx, path);
                        let raw_name = Path::new(path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.clone());
                        let short_name: String = if raw_name.chars().count() > 22 {
                            format!("{}...", raw_name.chars().take(19).collect::<String>())
                        } else {
                            raw_name
                        };
                        let size_mb = std::fs::metadata(path)
                            .map(|m| m.len() as f64 / (1024.0 * 1024.0))
                            .unwrap_or(0.0);

                        egui::Frame::none()
                            .fill(pal.card_bg)
                            .stroke(Stroke::new(
                                if is_active || is_sel { 1.6 } else { 1.0 },
                                if is_active {
                                    pal.accent
                                } else if is_sel {
                                    Color32::from_rgb(56, 189, 248)
                                } else {
                                    pal.border
                                },
                            ))
                            .rounding(10.0)
                            .inner_margin(7.0)
                            .show(&mut cols[i], |ui| {
                                let w = ui.available_width();
                                let h = (w * 9.0 / 16.0).max(84.0);
                                if let Some(t) = tex {
                                    let resp = ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::new(w, h)).rounding(7.0).sense(egui::Sense::click()));
                                    if resp.double_clicked() {
                                        to_apply = Some(path.clone());
                                    } else if resp.clicked() {
                                        to_select = Some(path.clone());
                                    }
                                } else {
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
                                    ui.painter().rect_filled(rect, 7.0, pal.pill_bg);
                                    if resp.double_clicked() {
                                        to_apply = Some(path.clone());
                                    } else if resp.clicked() {
                                        to_select = Some(path.clone());
                                    }
                                }
                                ui.add_space(5.0);
                                ui.label(RichText::new(short_name).size(12.0).strong().color(pal.text));
                                ui.label(RichText::new(format!("{size_mb:.1} MB")).size(10.5).color(pal.subtext));
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    let apply_lbl = if is_active { "Active" } else { "Apply" };
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(apply_lbl).size(11.0).color(if is_active { Color32::WHITE } else { pal.text }))
                                                .fill(if is_active { pal.accent } else { pal.pill_bg })
                                                .min_size(Vec2::new(54.0, 24.0))
                                                .rounding(8.0),
                                        )
                                        .clicked()
                                    {
                                        to_apply = Some(path.clone());
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("★").size(11.0).color(if is_fav { Color32::WHITE } else { pal.text }))
                                                .fill(if is_fav { pal.accent } else { pal.pill_bg })
                                                .min_size(Vec2::new(26.0, 24.0))
                                                .rounding(8.0),
                                        )
                                        .clicked()
                                    {
                                        to_fav = Some(path.clone());
                                    }
                                    if ui.add(egui::Button::new(RichText::new("Dir").size(10.5)).fill(pal.pill_bg).min_size(Vec2::new(28.0, 24.0)).rounding(8.0)).clicked() {
                                        open_dir_in_file_manager(Path::new(path), true);
                                    }
                                    if ui.add(egui::Button::new(RichText::new("×").size(11.5)).fill(pal.pill_bg).min_size(Vec2::new(24.0, 24.0)).rounding(8.0)).clicked() {
                                        to_del = Some(path.clone());
                                    }
                                });
                            });
                    }
                });
                ui.add_space(8.0);
            }
        });

        if let Some(p) = to_select {
            self.selected_item = Some(p);
        }
        if let Some(p) = to_apply {
            self.selected_item = Some(p.clone());
            self.apply_wallpaper(p);
        }
        if let Some(p) = to_fav {
            self.config.toggle_favorite(&p);
            self.config.save();
        }
        if let Some(p) = to_del {
            self.config.remove_wallpaper(&p);
            self.config.save();
        }
    }

    fn draw_discover_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &Palette) {
        egui::Frame::none()
            .fill(pal.card_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .rounding(12.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Source:").size(12.0).color(pal.subtext));
                    for (src, lbl) in [
                        (OnlineSource::MyRepo, "My Repo (59)"),
                        (OnlineSource::MotionBgs, "MotionBGs"),
                        (OnlineSource::WallpaperWaves, "WallpaperWaves"),
                        (OnlineSource::LivelyApp, "LivelyApp"),
                    ] {
                        let active = self.online_source == src;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lbl)
                                        .size(12.0)
                                        .strong()
                                        .color(if active { Color32::WHITE } else { pal.text }),
                                )
                                .fill(if active { pal.accent } else { pal.pill_bg })
                                .rounding(14.0),
                            )
                            .clicked()
                        {
                            self.online_source = src;
                            self.online_items.clear();
                            self.start_online_search();
                        }
                    }
                });
                ui.add_space(6.0);
                if self.online_source == OnlineSource::MyRepo {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Category:").size(11.5).color(pal.subtext));
                        for cat in ["All", "Cars", "Characters", "Abstract", "Misc"] {
                            let active = self.store_cat_filter == cat;
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(cat).size(11.5).color(if active { Color32::WHITE } else { pal.text }))
                                        .fill(if active { pal.accent } else { pal.pill_bg })
                                        .rounding(12.0),
                                )
                                .clicked()
                            {
                                self.store_cat_filter = cat.to_string();
                            }
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Tags:").size(11.5).color(pal.subtext));
                        for (lbl, q) in [("Trending", ""), ("Anime", "anime"), ("Cyberpunk", "cyberpunk"), ("Gaming", "gaming"), ("Space", "space"), ("Nature", "nature")] {
                            let active = self.search_query == q;
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(lbl).size(11.5).color(if active { Color32::WHITE } else { pal.text }))
                                        .fill(if active { pal.accent } else { pal.pill_bg })
                                        .rounding(12.0),
                                )
                                .clicked()
                            {
                                self.search_query = q.to_string();
                                self.start_online_search();
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let sw = (ui.available_width() - 92.0).clamp(160.0, 420.0);
                    let sr = ui.add(egui::TextEdit::singleline(&mut self.search_query).desired_width(sw).hint_text("Search wallpapers..."));
                    let hit_enter = sr.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (hit_enter
                        || ui.add_enabled(!self.online_busy, egui::Button::new(RichText::new("Search").color(Color32::WHITE)).fill(pal.accent).min_size(Vec2::new(80.0, 26.0)).rounding(8.0)).clicked())
                        && !self.online_busy
                    {
                        self.start_online_search();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let uw = (ui.available_width() - 104.0).clamp(160.0, 420.0);
                    ui.add(egui::TextEdit::singleline(&mut self.direct_url).desired_width(uw).hint_text("Paste direct .mp4 or Web Video URL (YouTube, Vimeo, Twitch...)"));
                    if ui.add_enabled(!self.online_busy && !self.yt_busy && !self.direct_url.trim().is_empty(), egui::Button::new(if self.yt_busy { "Fetching..." } else { "Download" }).fill(pal.pill_bg).min_size(Vec2::new(92.0, 26.0)).rounding(8.0)).clicked() {
                        let u = self.direct_url.trim().to_string();
                        if youtube::is_ytdlp_url(&u) {
                            let cookies = self.config.ytdlp_cookies_browser.clone();
                            let (tx, rx) = mpsc::channel();
                            self.yt_rx = Some(rx);
                            self.yt_busy = true;
                            self.yt_error = None;
                            self.status_note = "Fetching stream metadata...".to_string();
                            std::thread::spawn(move || {
                                let res = youtube::fetch_youtube_info(&u, &cookies);
                                let _ = tx.send(YoutubeEvent::Meta(res));
                            });
                        } else {
                            self.start_online_download(u, "custom_url".to_string(), true);
                        }
                    }
                });
            });

        ui.add_space(10.0);
        if self.online_busy && self.online_items.is_empty() {
            // Website-style pulsing skeleton loading grid (3x2)
            let pulse = ((ctx.input(|i| i.time) * 3.0).sin() * 0.5 + 0.5) as f32;
            let skel_col = Color32::from_rgb(
                (30.0 + pulse * 14.0) as u8,
                (34.0 + pulse * 14.0) as u8,
                (44.0 + pulse * 16.0) as u8,
            );
            for _ in 0..2 {
                ui.columns(3, |cols| {
                    for c in 0..3 {
                        egui::Frame::none()
                            .fill(pal.card_bg)
                            .stroke(Stroke::new(1.0, pal.border))
                            .rounding(12.0)
                            .inner_margin(8.0)
                            .show(&mut cols[c], |ui| {
                                let w = ui.available_width();
                                let h = (w * 9.0 / 16.0).max(90.0);
                                let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
                                ui.painter().rect_filled(r, 8.0, skel_col);
                                ui.add_space(8.0);
                                let (t, _) = ui.allocate_exact_size(Vec2::new(w * 0.7, 14.0), egui::Sense::hover());
                                ui.painter().rect_filled(t, 4.0, skel_col);
                                ui.add_space(8.0);
                                let (b, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), egui::Sense::hover());
                                ui.painter().rect_filled(b, 8.0, skel_col);
                            });
                    }
                });
                ui.add_space(10.0);
            }
            return;
        }

        let sq = self.search_query.trim().to_lowercase();
        let items_clone: Vec<OnlineWallpaper> = self
            .online_items
            .iter()
            .filter(|item| {
                if self.online_source == OnlineSource::MyRepo {
                    let cat_ok = self.store_cat_filter == "All"
                        || item.category.eq_ignore_ascii_case(&self.store_cat_filter);
                    let q_ok = sq.is_empty() || item.title.to_lowercase().contains(&sq);
                    cat_ok && q_ok
                } else {
                    true
                }
            })
            .cloned()
            .collect();
        let mut dl_req: Option<(String, String, bool)> = None;
        let mut target_page: Option<u32> = None;
        let cols_count = ((ui.available_width() / 225.0).floor() as usize).clamp(2, 3);
        egui::ScrollArea::vertical()
            .id_salt(format!("discover_scroll_{}", self.online_page))
            .show(ui, |ui| {
            for chunk in items_clone.chunks(cols_count) {
                ui.columns(cols_count, |cols| {
                    for (i, item) in chunk.iter().enumerate() {
                        let tex = self.get_or_load_online_thumb(ctx, &item.id, &item.thumb_url, &item.mp4_url);
                        let is_dl = self.downloading_id.as_deref() == Some(item.id.as_str());
                        let short_title: String = if item.title.chars().count() > 26 {
                            format!("{}...", item.title.chars().take(23).collect::<String>())
                        } else {
                            item.title.clone()
                        };
                        let sel_idx = *self.selected_variants.get(&item.id).unwrap_or(&0);
                        let (chosen_label, chosen_url) = if let Some(v) = item.variants.get(sel_idx) {
                            (v.label.as_str(), v.url.clone())
                        } else {
                            let lbl = if item.mp4_url.contains("3840") || item.mp4_url.contains("2160") {
                                "4K"
                            } else if item.mp4_url.contains("1920x1080") {
                                "1080p"
                            } else {
                                "HD"
                            };
                            (lbl, item.mp4_url.clone())
                        };
                        if !self.size_requested.contains(&chosen_url) {
                            self.size_requested.insert(chosen_url.clone());
                            probe_remote_size_async(chosen_url.clone(), self.size_tx.clone());
                        }
                        let size_str = self
                            .remote_sizes
                            .get(&chosen_url)
                            .map(|s| s.as_str())
                            .unwrap_or("...");

                        egui::Frame::none()
                            .fill(pal.card_bg)
                            .stroke(Stroke::new(1.0, if is_dl { pal.accent } else { pal.border }))
                            .rounding(12.0)
                            .inner_margin(8.0)
                            .show(&mut cols[i], |ui| {
                                let w = ui.available_width();
                                let h = (w * 9.0 / 16.0).max(90.0);
                                if let Some(t) = tex {
                                    ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::new(w, h)).rounding(8.0));
                                } else {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
                                    ui.painter().rect_filled(rect, 8.0, pal.pill_bg);
                                }
                                ui.add_space(6.0);
                                ui.label(RichText::new(short_title).size(13.0).strong().color(pal.text));
                                ui.label(
                                    RichText::new(format!("{} · {} · {}", item.category, chosen_label, size_str))
                                        .size(10.5)
                                        .color(pal.accent),
                                );
                                if item.variants.len() > 1 {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for (vi, v) in item.variants.iter().enumerate() {
                                            let active = vi == sel_idx;
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(&v.label)
                                                            .size(10.5)
                                                            .color(if active { Color32::WHITE } else { pal.text }),
                                                    )
                                                    .fill(if active { Color32::from_rgb(56, 189, 248) } else { pal.pill_bg })
                                                    .rounding(6.0),
                                                )
                                                .clicked()
                                            {
                                                self.selected_variants.insert(item.id.clone(), vi);
                                            }
                                        }
                                    });
                                }
                                ui.add_space(6.0);
                                if is_dl {
                                    ui.label(RichText::new("Downloading...").size(12.0).strong().color(pal.accent));
                                } else {
                                    ui.horizontal(|ui| {
                                        let hw = ((w - 8.0) / 2.0).max(48.0);
                                        if ui.add_enabled(!self.online_busy, egui::Button::new("Download").fill(pal.pill_bg).min_size(Vec2::new(hw, 28.0)).rounding(10.0)).clicked() {
                                            dl_req = Some((chosen_url.clone(), item.id.clone(), false));
                                        }
                                        if ui.add_enabled(!self.online_busy, egui::Button::new(RichText::new("Apply").color(Color32::WHITE)).fill(pal.accent).min_size(Vec2::new(hw, 28.0)).rounding(10.0)).clicked() {
                                            dl_req = Some((chosen_url.clone(), item.id.clone(), true));
                                        }
                                    });
                                }
                            });
                    }
                });
                ui.add_space(10.0);
            }
            if self.online_source != OnlineSource::MyRepo && !items_clone.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let cur = self.online_page.max(1);
                    if ui
                        .add_enabled(
                            !self.online_busy && cur > 1,
                            egui::Button::new("< Prev").fill(pal.pill_bg).min_size(Vec2::new(68.0, 30.0)).rounding(10.0),
                        )
                        .clicked()
                    {
                        target_page = Some(cur - 1);
                    }
                    let start_p = cur.saturating_sub(2).max(1);
                    for p in start_p..=(start_p + 4) {
                        let active = p == cur;
                        if ui
                            .add_enabled(
                                !self.online_busy,
                                egui::Button::new(
                                    RichText::new(format!("{p}"))
                                        .strong()
                                        .color(if active { Color32::WHITE } else { pal.text }),
                                )
                                .fill(if active { pal.accent } else { pal.pill_bg })
                                .min_size(Vec2::new(32.0, 30.0))
                                .rounding(10.0),
                            )
                            .clicked()
                        {
                            target_page = Some(p);
                        }
                    }
                    if ui
                        .add_enabled(
                            !self.online_busy,
                            egui::Button::new(RichText::new("Next >").color(Color32::WHITE).strong())
                                .fill(pal.accent)
                                .min_size(Vec2::new(72.0, 30.0))
                                .rounding(10.0),
                        )
                        .clicked()
                    {
                        target_page = Some(cur + 1);
                    }
                });
                ui.add_space(12.0);
            }
        });
        if let Some(p) = target_page {
            self.load_online_page(p);
        }
        if let Some((u, id, apply)) = dl_req {
            self.start_online_download(u, id, apply);
        }
    }

    fn draw_youtube_view(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        egui::Frame::none()
            .fill(pal.card_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .rounding(12.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Web Live Stream · 1000+ Sites (0 MB Disk)").size(16.0).strong().color(pal.text));
                ui.label(RichText::new("Stream from YouTube, Vimeo, Twitch, TikTok, X, Reddit & more directly onto your desktop without downloading.").size(12.0).color(pal.subtext));
                ui.add_space(10.0);
                let mut audio_changed = false;
                ui.horizontal_wrapped(|ui| {
                    if toggle_row(ui, "Stream Audio (720p MP4)", &mut self.config.yt_stream_audio, pal) {
                        audio_changed = true;
                    }
                    if self.config.yt_stream_audio {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Volume:").size(12.0).color(pal.subtext));
                        if ui.add(egui::Slider::new(&mut self.config.yt_stream_volume, 0.0..=1.0).show_value(false)).changed() {
                            audio_changed = true;
                        }
                        ui.label(RichText::new(format!("{}%", (self.config.yt_stream_volume * 100.0).round() as u32)).size(11.5).color(pal.text));
                    }
                });
                if audio_changed {
                    self.config.save();
                    notify_daemon(WM_UI_SET_AUDIO, 0);
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Cookies:").size(12.0).color(pal.subtext));
                    for (val, lbl) in [
                        ("", "None"),
                        ("brave", "Brave"),
                        ("edge", "Edge"),
                        ("chrome", "Chrome"),
                        ("firefox", "Firefox"),
                    ] {
                        let act = self.config.ytdlp_cookies_browser.eq_ignore_ascii_case(val);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lbl)
                                        .size(11.5)
                                        .color(if act { Color32::WHITE } else { pal.text }),
                                )
                                .fill(if act { pal.accent } else { pal.pill_bg })
                                .rounding(8.0),
                            )
                            .clicked()
                        {
                            self.config.ytdlp_cookies_browser = val.to_string();
                            self.config.save();
                        }
                    }
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(
                            !self.yt_busy,
                            egui::Button::new(RichText::new("Update yt-dlp").size(11.5))
                                .fill(pal.pill_bg)
                                .rounding(8.0),
                        )
                        .clicked()
                    {
                        let (tx, rx) = mpsc::channel();
                        self.yt_rx = Some(rx);
                        self.yt_busy = true;
                        self.yt_error = None;
                        self.status_note = "Updating yt-dlp.exe...".to_string();
                        std::thread::spawn(move || {
                            let _ = tx.send(YoutubeEvent::YtdlpUpdated(youtube::update_ytdlp()));
                        });
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let uw = (ui.available_width() - 135.0).clamp(180.0, 460.0);
                    ui.add(egui::TextEdit::singleline(&mut self.yt_stream_url).desired_width(uw).hint_text("https://youtube.com/watch?v=..."));
                    if ui
                        .add_enabled(
                            !self.yt_busy && !self.yt_stream_url.trim().is_empty(),
                            egui::Button::new(RichText::new(if self.yt_busy { "Resolving..." } else { "Stream Live" }).color(Color32::WHITE).strong())
                                .fill(pal.accent)
                                .min_size(Vec2::new(120.0, 30.0))
                                .rounding(8.0),
                        )
                        .clicked()
                    {
                        let u = self.yt_stream_url.trim().to_string();
                        let with_audio = self.config.yt_stream_audio;
                        let cookies = self.config.ytdlp_cookies_browser.clone();
                        let (tx, rx) = mpsc::channel();
                        self.yt_rx = Some(rx);
                        self.yt_busy = true;
                        self.yt_error = None;
                        self.status_note = "Resolving stream URL...".to_string();
                        std::thread::spawn(move || {
                            let res = youtube::resolve_stream_url(&u, with_audio, &cookies);
                            let _ = tx.send(YoutubeEvent::StreamChecked(u, res));
                        });
                    }
                });
            });

        ui.add_space(12.0);

        egui::Frame::none()
            .fill(pal.card_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .rounding(12.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Web Video Auto-Trim & Offline Loop").size(16.0).strong().color(pal.text));
                ui.label(RichText::new("Fetch metadata from any supported site, pick a 15s–30s loopable segment, and save an optimized offline .mp4.").size(12.0).color(pal.subtext));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let uw = (ui.available_width() - 135.0).clamp(180.0, 460.0);
                    ui.add(egui::TextEdit::singleline(&mut self.direct_url).desired_width(uw).hint_text("Paste YouTube / Vimeo / Twitch / TikTok URL..."));
                    if ui
                        .add_enabled(
                            !self.yt_busy && !self.direct_url.trim().is_empty(),
                            egui::Button::new(RichText::new(if self.yt_busy { "Fetching..." } else { "Fetch & Trim" }).color(Color32::WHITE).strong())
                                .fill(Color32::from_rgb(56, 189, 248))
                                .min_size(Vec2::new(120.0, 30.0))
                                .rounding(8.0),
                        )
                        .clicked()
                    {
                        let u = self.direct_url.trim().to_string();
                        let cookies = self.config.ytdlp_cookies_browser.clone();
                        let (tx, rx) = mpsc::channel();
                        self.yt_rx = Some(rx);
                        self.yt_busy = true;
                        self.yt_error = None;
                        self.status_note = "Fetching stream metadata...".to_string();
                        std::thread::spawn(move || {
                            let res = youtube::fetch_youtube_info(&u, &cookies);
                            let _ = tx.send(YoutubeEvent::Meta(res));
                        });
                    }
                });
                if self.yt_busy {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(&self.status_note).size(12.0).color(Color32::from_rgb(56, 189, 248)));
                    });
                }
                if let Some(ref err) = self.yt_error {
                    ui.add_space(8.0);
                    ui.label(RichText::new(err).size(12.0).color(Color32::from_rgb(248, 113, 113)));
                }
            });

        if let Some(ref active_src) = self
            .config
            .wallpaper_path
            .clone()
            .filter(|p| youtube::is_ytdlp_url(p))
        {
            ui.add_space(12.0);
            let (cur, dur, paused) = read_playback_state();
            egui::Frame::none()
                .fill(pal.card_bg)
                .stroke(Stroke::new(1.0, pal.accent))
                .rounding(12.0)
                .inner_margin(18.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mini Media Player").size(15.5).strong().color(pal.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} / {}", fmt_time(cur), fmt_time(dur)))
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::from_rgb(56, 189, 248)),
                            );
                        });
                    });
                    let short_src: String = if active_src.chars().count() > 68 {
                        format!("{}...", active_src.chars().take(65).collect::<String>())
                    } else {
                        active_src.clone()
                    };
                    ui.label(RichText::new(short_src).size(11.5).color(pal.subtext));
                    ui.add_space(8.0);

                    if dur > 0.5 {
                        let mut seek_pos = cur.clamp(0.0, dur);
                        let resp = ui.add(
                            egui::Slider::new(&mut seek_pos, 0.0..=dur)
                                .show_value(false),
                        );
                        if resp.drag_stopped() || (resp.clicked() && !resp.dragged()) {
                            notify_daemon(WM_UI_SEEK, (seek_pos * 10.0).round() as usize);
                        }
                        ui.add_space(6.0);
                    }

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(egui::Button::new("-10s").fill(pal.pill_bg).min_size(Vec2::new(56.0, 28.0)).rounding(8.0))
                            .clicked()
                        {
                            let target = (cur - 10.0).max(0.0);
                            notify_daemon(WM_UI_SEEK, (target * 10.0).round() as usize);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if paused { "Resume" } else { "Pause" })
                                        .color(Color32::WHITE)
                                        .strong(),
                                )
                                .fill(pal.accent)
                                .min_size(Vec2::new(92.0, 28.0))
                                .rounding(8.0),
                            )
                            .clicked()
                        {
                            notify_daemon(WM_UI_PLAY_PAUSE, 0);
                        }
                        if ui
                            .add(egui::Button::new("+10s").fill(pal.pill_bg).min_size(Vec2::new(56.0, 28.0)).rounding(8.0))
                            .clicked()
                        {
                            let target = if dur > 0.5 { (cur + 10.0).min(dur - 0.5) } else { cur + 10.0 };
                            notify_daemon(WM_UI_SEEK, (target.max(0.0) * 10.0).round() as usize);
                        }
                        ui.add_space(12.0);
                        ui.label(RichText::new(format!("Speed: {:.2}x", self.config.playback_speed)).size(12.0).color(pal.subtext));
                        for s in [0.5_f32, 1.0, 1.5, 2.0] {
                            let act = (self.config.playback_speed - s).abs() < 0.05;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{s}x"))
                                            .size(11.0)
                                            .color(if act { Color32::WHITE } else { pal.text }),
                                    )
                                    .fill(if act { Color32::from_rgb(56, 189, 248) } else { pal.pill_bg })
                                    .rounding(6.0),
                                )
                                .clicked()
                            {
                                self.config.playback_speed = s;
                                self.config.save();
                                notify_daemon(WM_UI_SET_SPEED, 0);
                            }
                        }
                    });
                });
        }
    }

    fn draw_shaders_view(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Interactive D3D11 GPU Shaders").size(18.0).strong().color(pal.text));
                ui.label(RichText::new("Real-time HLSL shaders reacting to Windows audio (and optional mouse).").size(12.0).color(pal.subtext));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle_row(ui, "Mouse Interaction", &mut self.config.shader_mouse_reactive, pal) {
                    self.config.save();
                }
            });
        });
        ui.add_space(14.0);

        let mut picked: Option<&str> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for chunk in SHADERS.chunks(3) {
                ui.columns(3, |cols| {
                    for (i, (name, desc, tint)) in chunk.iter().enumerate() {
                        let active = self.config.active_shader.as_deref() == Some(*name);
                        egui::Frame::none()
                            .fill(pal.card_bg)
                            .stroke(Stroke::new(if active { 1.5 } else { 1.0 }, if active { pal.accent } else { pal.border }))
                            .rounding(12.0)
                            .inner_margin(10.0)
                            .show(&mut cols[i], |ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 92.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 8.0, *tint);
                                ui.add_space(8.0);
                                ui.label(RichText::new(*name).size(14.0).strong().color(pal.text));
                                ui.label(RichText::new(*desc).size(11.5).color(pal.subtext));
                                ui.add_space(8.0);
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(if active { "Active" } else { "Apply Shader" }).color(if active { Color32::WHITE } else { pal.text }))
                                            .fill(if active { pal.accent } else { pal.pill_bg })
                                            .min_size(Vec2::new(ui.available_width(), 30.0))
                                            .rounding(10.0),
                                    )
                                    .clicked()
                                {
                                    picked = Some(*name);
                                }
                            });
                    }
                });
                ui.add_space(12.0);
            }
        });
        if let Some(s) = picked {
            self.apply_shader(s);
        }
    }

    fn draw_settings_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &Palette) {
        egui::Frame::none()
            .fill(pal.card_bg)
            .stroke(Stroke::new(1.0, pal.border))
            .rounding(12.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Appearance, Playback & Power").size(16.0).strong().color(pal.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("Installed: v{CURRENT_VERSION}"))
                                .size(12.5)
                                .strong()
                                .color(Color32::from_rgb(56, 189, 248)),
                        );
                    });
                });
                ui.add_space(12.0);

                let mut changed = false;
                let mut svc_toggled = false;
                if toggle_row(ui, "Enable Live Wallpaper Service", &mut self.config.service_enabled, pal) {
                    svc_toggled = true;
                    changed = true;
                }
                ui.add_space(8.0);
                if toggle_row(ui, "Dark Mode", &mut self.config.dark_mode, pal) {
                    apply_visuals(ctx, self.config.dark_mode);
                    changed = true;
                }
                ui.add_space(8.0);
                changed |= toggle_row(ui, "Auto-Pause on Fullscreen / Maximized Apps", &mut self.config.auto_pause_fullscreen, pal);
                ui.add_space(8.0);
                changed |= toggle_row(ui, "Auto-Pause on Battery / Power Saver", &mut self.config.auto_pause_battery, pal);
                ui.add_space(8.0);
                changed |= toggle_row(ui, "Smart 1080p iGPU Cache (FFmpeg)", &mut self.config.smart_downscale, pal);
                ui.add_space(8.0);
                let startup_lbl = if cfg!(windows) {
                    "Start with Windows"
                } else {
                    "Start on Login"
                };
                if toggle_row(ui, startup_lbl, &mut self.config.start_with_windows, pal) {
                    set_startup(self.config.start_with_windows);
                    changed = true;
                }

                if changed {
                    self.config.save();
                    notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                    if svc_toggled {
                        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
                    }
                }

                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(egui::Button::new("Clear 1080p Cache").fill(pal.pill_bg).rounding(10.0).min_size(Vec2::new(150.0, 32.0))).clicked() {
                        let n = ffmpeg::clear_cache();
                        self.status_note = format!("Cleared {n} cached file(s)");
                    }
                    ui.add_space(10.0);
                    if ui
                        .add_enabled(
                            !self.update_busy,
                            egui::Button::new("Check for Updates").fill(pal.pill_bg).rounding(10.0).min_size(Vec2::new(140.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.start_update_check();
                    }
                    if let Some(upd) = self.available_update.clone() {
                        if ui
                            .add_enabled(
                                !self.update_busy,
                                egui::Button::new(RichText::new(format!("Install {}", upd.version)).color(Color32::WHITE))
                                    .fill(Color32::from_rgb(16, 185, 129))
                                    .rounding(10.0)
                                    .min_size(Vec2::new(120.0, 32.0)),
                            )
                            .clicked()
                        {
                            self.start_update_install(upd.setup_url);
                        }
                    }
                    ui.label(RichText::new(&self.update_msg).size(12.0).color(pal.subtext));
                });
            });
    }
}

fn toggle_row(ui: &mut egui::Ui, label: &str, value: &mut bool, pal: &Palette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if toggle_switch(ui, value, pal).clicked() {
            changed = true;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(label).size(13.0).color(pal.text));
    });
    changed
}

fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, pal: &Palette) -> egui::Response {
    let desired_size = Vec2::new(38.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let bg = if *on { pal.accent } else { pal.pill_bg };
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, bg);
        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        ui.painter().circle_filled(egui::pos2(circle_x, rect.center().y), radius - 2.5, Color32::WHITE);
    }
    response
}

fn read_playback_state() -> (f64, f64, bool) {
    let p = app_data_dir().join("playback_state.json");
    if let Ok(txt) = std::fs::read_to_string(p) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            let cur = v.get("cur").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let dur = v.get("dur").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let paused = v.get("paused").and_then(|x| x.as_bool()).unwrap_or(false);
            return (cur, dur, paused);
        }
    }
    (0.0, 0.0, false)
}

fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
