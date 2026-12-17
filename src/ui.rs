use crate::config::{downloads_dir, set_startup, AppConfig};
use crate::desktop::{enumerate_monitors, MonitorRect};
use crate::ffmpeg::{self, CompressEvent, VideoStats};
use crate::online::{
    download_video, ensure_online_thumb_async, fetch_curated_store, fetch_motionbgs,
    get_online_thumb_path, OnlineWallpaper,
};
use eframe::egui::{self, Color32, ColorImage, RichText, Rounding, Stroke, TextureHandle, Vec2};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

pub const WM_UI_PLAY_PAUSE: u32 = 0x8000 + 20;
pub const WM_UI_RELOAD_CONFIG: u32 = 0x8000 + 21;
pub const WM_UI_APPLY_WALLPAPER: u32 = 0x8000 + 22;

const SHADERS: [(&str, &str, Color32); 6] = [
    ("Nebula Drift", "Deep-space glowing orbs · Mouse + Audio", Color32::from_rgb(59, 130, 246)),
    ("Synthwave Grid", "Retro neon horizon · Mouse + Audio", Color32::from_rgb(236, 72, 153)),
    ("Aurora Pulse", "Northern lights waves · Mouse + Audio", Color32::from_rgb(16, 185, 129)),
    ("Cyber Matrix", "Glowing neon digital rain · Mouse + Audio", Color32::from_rgb(34, 197, 94)),
    ("Solar Eclipse", "Swirling plasma corona · Mouse + Audio", Color32::from_rgb(249, 115, 22)),
    ("Ocean Plasma", "Iridescent liquid waves · Mouse + Audio", Color32::from_rgb(6, 182, 212)),
];

#[derive(PartialEq, Clone, Copy)]
enum DockTab {
    Library,
    Shaders,
    Discover,
    Settings,
}

enum OnlineEvent {
    SearchDone(Result<Vec<OnlineWallpaper>, String>),
    DownloadDone(Result<String, String>, bool),
}

fn notify_daemon(msg: u32, wparam: usize) {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("LiveWallTrayClass"), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, msg, WPARAM(wparam), LPARAM(0));
            }
        }
    }
}

pub fn run_ui() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LiveWall")
            .with_inner_size([920.0, 660.0])
            .with_min_inner_size([680.0, 520.0]),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "LiveWall",
        options,
        Box::new(|cc| Ok(Box::new(LiveWallApp::new(cc)))),
    );
}

struct CompressProgressState {
    orig_path: String,
    progress: f32,
    rx: Receiver<CompressEvent>,
    cancel: Arc<AtomicBool>,
}

struct LiveWallApp {
    config: AppConfig,
    monitors: Vec<MonitorRect>,
    selected_monitor: usize,
    thumbs: HashMap<String, Option<TextureHandle>>,
    tab: DockTab,
    search_query: String,
    direct_url: String,
    online_items: Vec<OnlineWallpaper>,
    online_busy: bool,
    online_rx: Option<Receiver<OnlineEvent>>,
    pending_compress_prompt: Option<(String, VideoStats)>,
    compress_state: Option<CompressProgressState>,
    status_note: String,
}

impl LiveWallApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        let bg = Color32::from_rgb(14, 16, 21);
        visuals.panel_fill = bg;
        visuals.window_fill = bg;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 34, 44);
        visuals.widgets.inactive.rounding = Rounding::same(10.0);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 50, 64);
        visuals.widgets.hovered.rounding = Rounding::same(10.0);
        visuals.widgets.active.bg_fill = Color32::from_rgb(59, 130, 246);
        visuals.widgets.active.rounding = Rounding::same(10.0);
        cc.egui_ctx.set_visuals(visuals);

        let mut config = AppConfig::load();
        if config.scan_watched_folders() > 0 {
            config.save();
        }
        for p in &config.recent_wallpapers {
            ffmpeg::ensure_thumbnail_async(p.clone());
        }
        let monitors = enumerate_monitors();

        Self {
            config,
            monitors,
            selected_monitor: 0,
            thumbs: HashMap::new(),
            tab: DockTab::Library,
            search_query: String::new(),
            direct_url: String::new(),
            online_items: Vec::new(),
            online_busy: false,
            online_rx: None,
            pending_compress_prompt: None,
            compress_state: None,
            status_note: "1080p · iGPU Accelerated".to_string(),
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
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(path);
        self.status_note = format!("Active: {name}");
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
        self.status_note = "Compressing video for your screen...".to_string();
    }

    fn apply_shader(&mut self, name: &str) {
        self.config.active_shader = Some(name.to_string());
        self.config.save();
        notify_daemon(WM_UI_RELOAD_CONFIG, 0);
        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
        self.status_note = format!("Shader: {name} (D3D11)");
    }

    fn start_curated_store(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = "Loading My Repo Store...".to_string();
        std::thread::spawn(move || {
            let res = fetch_curated_store();
            let _ = tx.send(OnlineEvent::SearchDone(res));
        });
    }

    fn start_online_search(&mut self) {
        let q = self.search_query.clone();
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = if q.trim().is_empty() {
            "Loading MotionBGs Trending...".to_string()
        } else {
            format!("Searching MotionBGs for '{q}'...")
        };
        std::thread::spawn(move || {
            let res = fetch_motionbgs(&q);
            let _ = tx.send(OnlineEvent::SearchDone(res));
        });
    }

    fn start_online_download(&mut self, url: String, title: String, apply_after: bool) {
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = format!("Downloading '{title}'...");
        std::thread::spawn(move || {
            let res = download_video(&url, &title).map(|p| p.to_string_lossy().into_owned());
            let _ = tx.send(OnlineEvent::DownloadDone(res, apply_after));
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

impl eframe::App for LiveWallApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(ref rx) = self.online_rx {
            if let Ok(ev) = rx.try_recv() {
                self.online_busy = false;
                self.online_rx = None;
                match ev {
                    OnlineEvent::SearchDone(Ok(items)) => {
                        self.status_note = format!("Found {} wallpaper(s)", items.len());
                        self.online_items = items;
                    }
                    OnlineEvent::SearchDone(Err(e)) => self.status_note = e,
                    OnlineEvent::DownloadDone(Ok(path), apply_after) => {
                        if apply_after {
                            self.apply_wallpaper(path);
                            self.tab = DockTab::Library;
                        } else {
                            self.config.add_recent(&path);
                            ffmpeg::ensure_thumbnail_async(path.clone());
                            self.config.save();
                            let name = Path::new(&path)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or(path);
                            self.status_note = format!("Saved to Downloaded: {name}");
                        }
                    }
                    OnlineEvent::DownloadDone(Err(e), _) => self.status_note = e,
                }
            }
        }

        let bg_obsidian = Color32::from_rgb(14, 16, 21);
        let card_bg = Color32::from_rgb(22, 25, 34);
        let border_col = Color32::from_rgb(42, 47, 60);
        let accent = Color32::from_rgb(59, 130, 246);

        // Poll active FFmpeg compression progress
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
            match res {
                Ok(_) => {
                    if let Some(p) = orig {
                        self.commit_apply_wallpaper(p);
                    }
                }
                Err(e) => {
                    self.status_note = e;
                }
            }
        }

        // Confirmation Modal before compressing oversized/high-bitrate video
        if let Some((path, stats)) = self.pending_compress_prompt.clone() {
            let mut action: Option<u8> = None;
            egui::Window::new("Optimize Video for Screen Size?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(Color32::from_rgb(24, 28, 38))
                        .stroke(Stroke::new(1.0, accent))
                        .rounding(14.0)
                        .inner_margin(18.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(
                        RichText::new(format!(
                            "This video is {}p ({:.1} MB). Compressing it to 1080p saves RAM & iGPU power.",
                            stats.height, stats.size_mb
                        ))
                        .size(13.0)
                        .color(Color32::from_rgb(229, 231, 235)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Note: Video compression takes some time. Wallpaper will apply once compression finishes.")
                            .size(12.0)
                            .color(Color32::from_rgb(156, 163, 175)),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Yes, Compress & Apply").color(Color32::WHITE).strong())
                                    .fill(accent)
                                    .min_size(Vec2::new(160.0, 32.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            action = Some(1);
                        }
                        if ui
                            .add(
                                egui::Button::new("No, Apply Original")
                                    .min_size(Vec2::new(135.0, 32.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            action = Some(2);
                        }
                        if ui
                            .add(egui::Button::new("Cancel").min_size(Vec2::new(80.0, 32.0)).rounding(8.0))
                            .clicked()
                        {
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
                Some(3) => {
                    self.pending_compress_prompt = None;
                }
                _ => {}
            }
        }

        // Sleek Progress Bar Modal during compression
        if let Some(ref cs) = self.compress_state {
            let mut do_cancel = false;
            egui::Window::new("Compressing Video...")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(Color32::from_rgb(24, 28, 38))
                        .stroke(Stroke::new(1.0, accent))
                        .rounding(14.0)
                        .inner_margin(18.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(
                        RichText::new("Video compression takes some time — please wait...")
                            .size(13.0)
                            .color(Color32::WHITE),
                    );
                    ui.add_space(10.0);
                    ui.add(
                        egui::ProgressBar::new(cs.progress)
                            .show_percentage()
                            .animate(true)
                            .desired_height(16.0)
                            .rounding(8.0),
                    );
                    ui.add_space(12.0);
                    if ui
                        .add(egui::Button::new("Cancel Compression").rounding(8.0).min_size(Vec2::new(140.0, 30.0)))
                        .clicked()
                    {
                        do_cancel = true;
                    }
                });
            if do_cancel {
                cs.cancel.store(true, Ordering::Relaxed);
            }
        }

        // Minimal Top Header
        egui::TopBottomPanel::top("top_bar")
            .frame(egui::Frame::none().fill(bg_obsidian).inner_margin(egui::Margin::symmetric(24.0, 12.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("LiveWall").size(20.0).strong().color(Color32::WHITE));
                    ui.add_space(10.0);
                    ui.label(RichText::new(&self.status_note).size(12.0).color(Color32::from_rgb(140, 150, 168)));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("+ Add Video").color(Color32::WHITE).strong())
                                    .fill(accent)
                                    .min_size(Vec2::new(112.0, 30.0))
                                    .rounding(15.0),
                            )
                            .clicked()
                        {
                            if let Some(file) = rfd::FileDialog::new()
                                .add_filter("Animated Wallpapers", &["mp4", "mkv", "webm", "mov", "gif", "m4v", "avi", "wmv"])
                                .pick_file()
                            {
                                self.apply_wallpaper(file.to_string_lossy().into_owned());
                            }
                        }
                        ui.add_space(6.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("+ Add Folder").color(Color32::WHITE))
                                    .min_size(Vec2::new(112.0, 30.0))
                                    .rounding(15.0),
                            )
                            .clicked()
                        {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                let added = self.config.add_folder_and_scan(&folder);
                                self.config.save();
                                for p in &self.config.recent_wallpapers {
                                    ffmpeg::ensure_thumbnail_async(p.clone());
                                }
                                self.tab = DockTab::Library;
                                self.status_note = format!("Loaded {added} new wallpaper(s) from folder");
                            }
                        }
                    });
                });
            });

        // Floating Frosted-Glass Pill Dock (Bottom-Center)
        egui::TopBottomPanel::bottom("floating_dock")
            .frame(egui::Frame::none().fill(bg_obsidian).inner_margin(egui::Margin::symmetric(0.0, 12.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let dock_w = 396.0;
                    ui.add_space(((ui.available_width() - dock_w) / 2.0).max(0.0));
                    egui::Frame::none()
                        .fill(Color32::from_rgb(26, 30, 40))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(55, 62, 78)))
                        .rounding(24.0)
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let tabs = [
                                    (DockTab::Library, "Library"),
                                    (DockTab::Shaders, "Shaders"),
                                    (DockTab::Discover, "Discover"),
                                    (DockTab::Settings, "Settings"),
                                ];
                                for (t, label) in tabs {
                                    let active = self.tab == t;
                                    let btn = egui::Button::new(
                                        RichText::new(label)
                                            .size(13.0)
                                            .strong()
                                            .color(if active { Color32::WHITE } else { Color32::from_rgb(165, 175, 190) }),
                                    )
                                    .fill(if active { accent } else { Color32::TRANSPARENT })
                                    .min_size(Vec2::new(88.0, 32.0))
                                    .rounding(18.0);
                                    if ui.add(btn).clicked() {
                                        self.tab = t;
                                        if t == DockTab::Discover && self.online_items.is_empty() && !self.online_busy {
                                            self.start_online_search();
                                        }
                                    }
                                }
                            });
                        });
                });
            });

        // Main Content Stage
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(bg_obsidian).inner_margin(egui::Margin::symmetric(24.0, 4.0)))
            .show(ctx, |ui| match self.tab {
                DockTab::Library => self.draw_library_stage(ctx, ui, card_bg, border_col, accent),
                DockTab::Shaders => self.draw_shaders_tab(ui, card_bg, border_col, accent),
                DockTab::Discover => self.draw_discover_tab(ctx, ui, card_bg, border_col, accent),
                DockTab::Settings => self.draw_settings_tab(ui, card_bg, border_col),
            });
    }
}

impl LiveWallApp {
    fn draw_library_stage(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        card_bg: Color32,
        border_col: Color32,
        accent: Color32,
    ) {
        // 1. Sleek Borderless Hero Banner
        let hero_w = ui.available_width().min(680.0);
        let hero_h = (hero_w * 9.0 / 16.0).min(245.0);

        ui.vertical_centered(|ui| {
            egui::Frame::none()
                .fill(Color32::from_rgb(19, 22, 30))
                .stroke(Stroke::new(1.0, Color32::from_rgb(44, 52, 70)))
                .rounding(14.0)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_max_width(hero_w);
                    let active_video = self.config.wallpaper_path.clone();
                    let active_shader = self.config.active_shader.clone();

                    if let Some(ref sname) = active_shader {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(hero_w - 12.0, hero_h - 42.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 10.0, Color32::from_rgb(28, 38, 72));
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("Active Shader: {sname}"),
                            egui::FontId::proportional(19.0),
                            Color32::WHITE,
                        );
                    } else if let Some(ref vpath) = active_video {
                        if let Some(tex) = self.get_or_load_thumb(ctx, vpath) {
                            ui.add(egui::Image::new(&tex).fit_to_exact_size(Vec2::new(hero_w - 12.0, hero_h - 42.0)).rounding(10.0));
                        } else {
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(hero_w - 12.0, hero_h - 42.0), egui::Sense::hover());
                            ui.painter().rect_filled(rect, 10.0, Color32::from_rgb(20, 24, 34));
                        }
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(hero_w - 12.0, hero_h - 42.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 10.0, Color32::from_rgb(20, 24, 34));
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Click '+ Add Video' or 'Discover' to set a Live Wallpaper",
                            egui::FontId::proportional(14.0),
                            Color32::from_rgb(156, 163, 175),
                        );
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let title = active_shader
                            .clone()
                            .or_else(|| {
                                active_video.as_deref().and_then(|p| {
                                    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned())
                                })
                            })
                            .unwrap_or_else(|| "No Active Wallpaper".to_string());

                        let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 4.0, Color32::from_rgb(52, 211, 153));
                        ui.label(RichText::new("ACTIVE · 1080p · iGPU").size(11.0).strong().color(Color32::from_rgb(52, 211, 153)));
                        ui.add_space(8.0);
                        ui.label(RichText::new(title).size(12.5).strong().color(Color32::WHITE));

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new("Play / Pause").rounding(12.0).min_size(Vec2::new(94.0, 26.0)))
                                .clicked()
                            {
                                notify_daemon(WM_UI_PLAY_PAUSE, 0);
                            }
                        });
                    });
                });
        });

        ui.add_space(12.0);

        // 2. Categorized Library: "My Added" & "Downloaded"
        let dl_dir = downloads_dir().to_string_lossy().to_lowercase();
        let all_paths = self.config.recent_wallpapers.clone();
        let mut my_added = Vec::new();
        let mut downloaded = Vec::new();
        for p in all_paths {
            if p.to_lowercase().starts_with(&dl_dir) {
                downloaded.push(p);
            } else {
                my_added.push(p);
            }
        }

        let mut to_apply: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Section A: My Added
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("My Added ({})", my_added.len()))
                        .size(14.0)
                        .strong()
                        .color(Color32::WHITE),
                );
            });
            ui.add_space(6.0);
            if my_added.is_empty() {
                ui.label(
                    RichText::new("Use '+ Add Video' or '+ Add Folder' to add your own wallpapers.")
                        .size(12.0)
                        .color(Color32::from_rgb(130, 140, 158)),
                );
            } else if to_apply.is_none() {
                to_apply = self.draw_card_row(ctx, ui, "row_my_added", &my_added, false, card_bg, border_col, accent);
            }

            ui.add_space(14.0);

            // Section B: Downloaded from Discover
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Downloaded ({})", downloaded.len()))
                        .size(14.0)
                        .strong()
                        .color(Color32::WHITE),
                );
            });
            ui.add_space(6.0);
            if downloaded.is_empty() {
                ui.label(
                    RichText::new("Wallpapers downloaded from 'Discover' will appear here.")
                        .size(12.0)
                        .color(Color32::from_rgb(130, 140, 158)),
                );
            } else if to_apply.is_none() {
                to_apply = self.draw_card_row(ctx, ui, "row_downloaded", &downloaded, true, card_bg, border_col, accent);
            }
        });

        if let Some(p) = to_apply {
            self.apply_wallpaper(p);
        }
    }

    fn draw_card_row(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        salt: &str,
        paths: &[String],
        is_discover: bool,
        card_bg: Color32,
        border_col: Color32,
        accent: Color32,
    ) -> Option<String> {
        let mut to_apply: Option<String> = None;
        egui::ScrollArea::horizontal().id_salt(salt).show(ui, |ui| {
            ui.horizontal(|ui| {
                for path in paths {
                    let is_active = self.config.active_shader.is_none()
                        && self.config.wallpaper_path.as_deref() == Some(path.as_str());
                    let tex = self.get_or_load_thumb(ctx, path);
                    let raw_name = Path::new(path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    let short_name: String = if raw_name.chars().count() > 24 {
                        format!("{}...", raw_name.chars().take(21).collect::<String>())
                    } else {
                        raw_name
                    };

                    egui::Frame::none()
                        .fill(card_bg)
                        .stroke(Stroke::new(if is_active { 1.5 } else { 1.0 }, if is_active { accent } else { border_col }))
                        .rounding(10.0)
                        .inner_margin(5.0)
                        .show(ui, |ui| {
                            ui.set_width(186.0);
                            ui.vertical(|ui| {
                                if let Some(t) = tex {
                                    let resp = ui.add(
                                        egui::Image::new(&t)
                                            .fit_to_exact_size(Vec2::new(176.0, 99.0))
                                            .rounding(7.0)
                                            .sense(egui::Sense::click()),
                                    );
                                    if resp.clicked() {
                                        to_apply = Some(path.clone());
                                    }
                                } else {
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(176.0, 99.0), egui::Sense::click());
                                    ui.painter().rect_filled(rect, 7.0, Color32::from_rgb(28, 32, 42));
                                    if resp.clicked() {
                                        to_apply = Some(path.clone());
                                    }
                                }
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(short_name).size(11.5).color(Color32::WHITE))
                                                .fill(Color32::TRANSPARENT),
                                        )
                                        .clicked()
                                    {
                                        to_apply = Some(path.clone());
                                    }
                                    if is_discover {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new("Discover").size(10.0).color(Color32::from_rgb(96, 165, 250)));
                                        });
                                    }
                                });
                            });
                        });
                    ui.add_space(8.0);
                }
            });
        });
        to_apply
    }

    fn draw_shaders_tab(&mut self, ui: &mut egui::Ui, card_bg: Color32, border_col: Color32, accent: Color32) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Interactive D3D11 GPU Shaders").size(18.0).strong().color(Color32::WHITE));
                ui.label(RichText::new("Real-time HLSL shaders reacting to Windows audio (and optional mouse).").size(12.0).color(Color32::from_rgb(156, 163, 175)));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle_row(ui, "Mouse Interaction", &mut self.config.shader_mouse_reactive) {
                    self.config.save();
                }
            });
        });
        ui.add_space(16.0);

        let mut picked: Option<&str> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for chunk in SHADERS.chunks(3) {
                ui.columns(3, |cols| {
                    for (i, (name, desc, tint)) in chunk.iter().enumerate() {
                        let active = self.config.active_shader.as_deref() == Some(*name);
                        egui::Frame::none()
                            .fill(card_bg)
                            .stroke(Stroke::new(if active { 1.5 } else { 1.0 }, if active { accent } else { border_col }))
                            .rounding(12.0)
                            .inner_margin(10.0)
                            .show(&mut cols[i], |ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 92.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 8.0, *tint);
                                ui.add_space(8.0);
                                ui.label(RichText::new(*name).size(14.0).strong().color(Color32::WHITE));
                                ui.label(RichText::new(*desc).size(11.5).color(Color32::from_rgb(156, 163, 175)));
                                ui.add_space(8.0);
                                if ui
                                    .add(
                                        egui::Button::new(if active { "Active" } else { "Apply Shader" })
                                            .fill(if active { accent } else { Color32::from_rgb(38, 43, 56) })
                                            .min_size(Vec2::new(ui.available_width(), 30.0))
                                            .rounding(8.0),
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

    fn draw_discover_tab(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        card_bg: Color32,
        border_col: Color32,
        accent: Color32,
    ) {
        egui::Frame::none()
            .fill(card_bg)
            .stroke(Stroke::new(1.0, border_col))
            .rounding(12.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.online_busy, egui::Button::new("Trending").fill(accent).rounding(12.0)).clicked() {
                        self.search_query.clear();
                        self.start_online_search();
                    }
                    if ui.add_enabled(!self.online_busy, egui::Button::new("My Repo Store").rounding(12.0)).clicked() {
                        self.start_curated_store();
                    }
                    for (lbl, q) in [("Anime", "anime"), ("Cyberpunk", "cyberpunk"), ("Gaming", "gaming"), ("Space", "space"), ("Nature", "nature")] {
                        if ui.add_enabled(!self.online_busy, egui::Button::new(lbl).rounding(12.0)).clicked() {
                            self.search_query = q.to_string();
                            self.start_online_search();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.search_query).desired_width(280.0).hint_text("Search MotionBGs..."));
                    if ui.add_enabled(!self.online_busy, egui::Button::new("Search").fill(accent).rounding(8.0)).clicked() {
                        self.start_online_search();
                    }
                    ui.add_space(12.0);
                    ui.add(egui::TextEdit::singleline(&mut self.direct_url).desired_width(240.0).hint_text("Paste direct .mp4 URL"));
                    if ui
                        .add_enabled(!self.online_busy && !self.direct_url.trim().is_empty(), egui::Button::new("Download").rounding(8.0))
                        .clicked()
                    {
                        let u = self.direct_url.trim().to_string();
                        self.start_online_download(u, "custom_url".to_string(), true);
                    }
                });
            });

        ui.add_space(10.0);
        if self.online_busy {
            ui.label("Loading wallpapers...");
            return;
        }

        let items_clone = self.online_items.clone();
        let mut dl_req: Option<(String, String, bool)> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for chunk in items_clone.chunks(3) {
                ui.columns(3, |cols| {
                    for (i, item) in chunk.iter().enumerate() {
                        let tex = self.get_or_load_online_thumb(ctx, &item.id, &item.thumb_url, &item.mp4_url);
                        let short_title: String = if item.title.chars().count() > 26 {
                            format!("{}...", item.title.chars().take(23).collect::<String>())
                        } else {
                            item.title.clone()
                        };

                        egui::Frame::none()
                            .fill(card_bg)
                            .stroke(Stroke::new(1.0, border_col))
                            .rounding(10.0)
                            .inner_margin(8.0)
                            .show(&mut cols[i], |ui| {
                                let card_w = ui.available_width();
                                let img_h = (card_w * 9.0 / 16.0).max(90.0);
                                if let Some(t) = tex {
                                    ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::new(card_w, img_h)).rounding(7.0));
                                } else {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, img_h), egui::Sense::hover());
                                    ui.painter().rect_filled(rect, 7.0, Color32::from_rgb(28, 32, 42));
                                }
                                ui.add_space(6.0);
                                ui.label(RichText::new(short_title).size(13.0).strong().color(Color32::WHITE));
                                ui.label(RichText::new(&item.category).size(10.5).color(Color32::from_rgb(96, 165, 250)));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let half_w = ((card_w - 6.0) / 2.0).max(60.0);
                                    if ui
                                        .add(egui::Button::new("Download").min_size(Vec2::new(half_w, 28.0)).rounding(7.0))
                                        .clicked()
                                    {
                                        dl_req = Some((item.mp4_url.clone(), item.id.clone(), false));
                                    }
                                    if ui
                                        .add(egui::Button::new("Apply").fill(accent).min_size(Vec2::new(half_w, 28.0)).rounding(7.0))
                                        .clicked()
                                    {
                                        dl_req = Some((item.mp4_url.clone(), item.id.clone(), true));
                                    }
                                });
                            });
                    }
                });
                ui.add_space(10.0);
            }
        });
        if let Some((u, id, apply)) = dl_req {
            self.start_online_download(u, id, apply);
        }
    }

    fn draw_settings_tab(&mut self, ui: &mut egui::Ui, card_bg: Color32, border_col: Color32) {
        egui::Frame::none()
            .fill(card_bg)
            .stroke(Stroke::new(1.0, border_col))
            .rounding(12.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.label(RichText::new("Playback, Power & Multi-Monitor").size(16.0).strong().color(Color32::WHITE));
                ui.add_space(12.0);

                let mut changed = false;
                changed |= toggle_row(ui, "Auto-Pause on Fullscreen / Maximized Apps", &mut self.config.auto_pause_fullscreen);
                ui.add_space(8.0);
                changed |= toggle_row(ui, "Auto-Pause on Battery / Power Saver", &mut self.config.auto_pause_battery);
                ui.add_space(8.0);
                changed |= toggle_row(ui, "Smart 1080p iGPU Auto-Optimize (FFmpeg)", &mut self.config.smart_downscale);
                ui.add_space(8.0);
                if toggle_row(ui, "Per-Monitor Independent Mode", &mut self.config.per_monitor) {
                    changed = true;
                    notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                    notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
                }
                ui.add_space(8.0);
                if toggle_row(ui, "Start with Windows", &mut self.config.start_with_windows) {
                    set_startup(self.config.start_with_windows);
                    changed = true;
                }

                if self.config.per_monitor && !self.monitors.is_empty() {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Target Display:").size(13.0));
                        for (idx, _m) in self.monitors.iter().enumerate() {
                            if ui.selectable_label(self.selected_monitor == idx, format!("Display {}", idx + 1)).clicked() {
                                self.selected_monitor = idx;
                            }
                        }
                    });
                }

                if changed {
                    self.config.save();
                    notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                }

                ui.add_space(16.0);
                if ui.add(egui::Button::new("Clear 1080p Cache").rounding(8.0).min_size(Vec2::new(150.0, 32.0))).clicked() {
                    let n = ffmpeg::clear_cache();
                    self.status_note = format!("Cleared {n} cached 1080p file(s)");
                }
            });
    }
}

fn toggle_row(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if toggle_switch(ui, value).clicked() {
            changed = true;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(label).size(13.0).color(Color32::from_rgb(229, 231, 235)));
    });
    changed
}

fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = Vec2::new(38.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let bg = if *on { Color32::from_rgb(59, 130, 246) } else { Color32::from_rgb(65, 71, 86) };
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, bg);
        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        ui.painter().circle_filled(egui::pos2(circle_x, rect.center().y), radius - 2.5, Color32::WHITE);
    }
    response
}
