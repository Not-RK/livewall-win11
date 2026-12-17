use crate::config::{set_startup, AppConfig};
use crate::desktop::{enumerate_monitors, MonitorRect};
use crate::ffmpeg;
use crate::online::{
    download_video, ensure_online_thumb_async, fetch_curated_store, fetch_motionbgs,
    get_online_thumb_path, OnlineWallpaper,
};
use eframe::egui::{self, Color32, ColorImage, RichText, Rounding, Stroke, TextureHandle, Vec2};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

pub const WM_UI_PLAY_PAUSE: u32 = 0x8000 + 20;
pub const WM_UI_RELOAD_CONFIG: u32 = 0x8000 + 21;
pub const WM_UI_APPLY_WALLPAPER: u32 = 0x8000 + 22;

const SHADERS: [&str; 3] = ["Nebula Drift", "Synthwave Grid", "Aurora Pulse"];

#[derive(PartialEq)]
enum Tab {
    Library,
    Online,
}

enum OnlineEvent {
    SearchDone(Result<Vec<OnlineWallpaper>, String>),
    DownloadDone(Result<String, String>),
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
            .with_title("LiveWall — Windows 11 Live Wallpaper")
            .with_inner_size([880.0, 640.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "LiveWall",
        options,
        Box::new(|cc| Ok(Box::new(LiveWallApp::new(cc)))),
    );
}

struct LiveWallApp {
    config: AppConfig,
    monitors: Vec<MonitorRect>,
    selected_monitor: usize,
    thumbs: HashMap<String, Option<TextureHandle>>,
    tab: Tab,
    search_query: String,
    direct_url: String,
    online_items: Vec<OnlineWallpaper>,
    online_busy: bool,
    online_rx: Option<Receiver<OnlineEvent>>,
    status_note: String,
}

impl LiveWallApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(18, 20, 26);
        visuals.window_fill = Color32::from_rgb(18, 20, 26);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 42, 52);
        visuals.widgets.inactive.rounding = Rounding::same(8.0);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(52, 58, 72);
        visuals.widgets.hovered.rounding = Rounding::same(8.0);
        visuals.widgets.active.bg_fill = Color32::from_rgb(59, 130, 246);
        visuals.widgets.active.rounding = Rounding::same(8.0);
        cc.egui_ctx.set_visuals(visuals);

        let config = AppConfig::load();
        for p in &config.recent_wallpapers {
            ffmpeg::ensure_thumbnail_async(p.clone());
        }
        let monitors = enumerate_monitors();

        Self {
            config,
            monitors,
            selected_monitor: 0,
            thumbs: HashMap::new(),
            tab: Tab::Library,
            search_query: String::new(),
            direct_url: String::new(),
            online_items: Vec::new(),
            online_busy: false,
            online_rx: None,
            status_note: "Native Windows Media Foundation · iGPU Accelerated".to_string(),
        }
    }

    fn apply_wallpaper(&mut self, path: String) {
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
        self.status_note = format!("Applied: {name}");
    }

    fn apply_shader(&mut self, name: &str) {
        self.config.active_shader = Some(name.to_string());
        self.config.save();
        notify_daemon(WM_UI_RELOAD_CONFIG, 0);
        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
        self.status_note = format!("Active Shader: {name} (D3D11 Mouse + Audio Reactive)");
    }

    fn start_curated_store(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = "Loading LiveWall Curated Store...".to_string();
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

    fn start_online_download(&mut self, url: String, title: String) {
        let (tx, rx) = mpsc::channel();
        self.online_rx = Some(rx);
        self.online_busy = true;
        self.status_note = format!("Downloading '{title}'...");
        std::thread::spawn(move || {
            let res = download_video(&url, &title).map(|p| p.to_string_lossy().into_owned());
            let _ = tx.send(OnlineEvent::DownloadDone(res));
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
    ) -> Option<TextureHandle> {
        let key = format!("online:{id}");
        if let Some(cached) = self.thumbs.get(&key) {
            if cached.is_some() {
                return cached.clone();
            }
        }
        let thumb_file = get_online_thumb_path(id);
        if thumb_file.exists() {
            if let Ok(img) = image::open(&thumb_file) {
                let rgb = img.to_rgb8();
                let size = [rgb.width() as usize, rgb.height() as usize];
                let color_img = ColorImage::from_rgb(size, rgb.as_raw());
                let tex = ctx.load_texture(&key, color_img, egui::TextureOptions::LINEAR);
                self.thumbs.insert(key, Some(tex.clone()));
                return Some(tex);
            }
        } else {
            ensure_online_thumb_async(id.to_string(), thumb_url.to_string());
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
                        self.status_note = format!("Found {} online MP4 wallpaper(s)", items.len());
                        self.online_items = items;
                    }
                    OnlineEvent::SearchDone(Err(e)) => {
                        self.status_note = e;
                    }
                    OnlineEvent::DownloadDone(Ok(path)) => {
                        self.apply_wallpaper(path);
                        self.tab = Tab::Library;
                    }
                    OnlineEvent::DownloadDone(Err(e)) => {
                        self.status_note = e;
                    }
                }
            }
        }

        let accent = Color32::from_rgb(59, 130, 246);
        let card_bg = Color32::from_rgb(28, 31, 40);
        let border_col = Color32::from_rgb(46, 51, 64);

        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(22, 25, 32))
                    .inner_margin(egui::Margin::symmetric(20.0, 14.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("LiveWall").size(22.0).strong().color(Color32::WHITE));
                        ui.label(
                            RichText::new("Windows 11 Native Video & D3D11 Shader Wallpaper")
                                .size(12.0)
                                .color(Color32::from_rgb(156, 163, 175)),
                        );
                    });

                    ui.add_space(20.0);
                    if ui
                        .selectable_label(self.tab == Tab::Library, RichText::new("Library").size(14.0))
                        .clicked()
                    {
                        self.tab = Tab::Library;
                    }
                    if ui
                        .selectable_label(self.tab == Tab::Online, RichText::new("Online Discover").size(14.0))
                        .clicked()
                    {
                        self.tab = Tab::Online;
                        if self.online_items.is_empty() && !self.online_busy {
                            self.start_online_search();
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Clear Cache")
                                        .color(Color32::from_rgb(229, 231, 235)),
                                )
                                .min_size(Vec2::new(100.0, 34.0))
                                .rounding(8.0),
                            )
                            .clicked()
                        {
                            let n = ffmpeg::clear_cache();
                            self.status_note = format!("Cleared {n} cached 1080p file(s)");
                        }

                        if ui
                            .add(
                                egui::Button::new(RichText::new("Play / Pause").color(Color32::WHITE))
                                    .min_size(Vec2::new(105.0, 34.0))
                                    .rounding(8.0),
                            )
                            .clicked()
                        {
                            notify_daemon(WM_UI_PLAY_PAUSE, 0);
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("+ Select Video").color(Color32::WHITE).strong(),
                                )
                                .fill(accent)
                                .min_size(Vec2::new(130.0, 34.0))
                                .rounding(8.0),
                            )
                            .clicked()
                        {
                            if let Some(file) = rfd::FileDialog::new()
                                .add_filter("Video Files", &["mp4", "mkv", "webm", "mov"])
                                .pick_file()
                            {
                                self.apply_wallpaper(file.to_string_lossy().into_owned());
                            }
                        }
                    });
                });
            });

        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(22, 25, 32))
                    .inner_margin(egui::Margin::symmetric(20.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(&self.status_note)
                        .size(12.0)
                        .color(Color32::from_rgb(156, 163, 175)),
                );
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(18, 20, 26))
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                if self.tab == Tab::Online {
                    egui::Frame::none()
                        .fill(card_bg)
                        .stroke(Stroke::new(1.0, border_col))
                        .rounding(12.0)
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Online Discover (MotionBGs 1080p + Curated Store)")
                                    .size(15.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Sources:").size(12.0).color(Color32::from_rgb(156, 163, 175)));
                                if ui
                                    .add_enabled(
                                        !self.online_busy,
                                        egui::Button::new("Trending").fill(accent).rounding(12.0),
                                    )
                                    .clicked()
                                {
                                    self.search_query.clear();
                                    self.start_online_search();
                                }
                                if ui
                                    .add_enabled(
                                        !self.online_busy,
                                        egui::Button::new("My Repo Store").rounding(12.0),
                                    )
                                    .clicked()
                                {
                                    self.start_curated_store();
                                }
                                let cats = [
                                    ("Anime", "anime"),
                                    ("Cyberpunk", "cyberpunk"),
                                    ("Gaming", "gaming"),
                                    ("Space", "space"),
                                    ("Nature", "nature"),
                                ];
                                let mut picked_cat: Option<&str> = None;
                                for (label, q) in cats {
                                    if ui
                                        .add_enabled(!self.online_busy, egui::Button::new(label).rounding(12.0))
                                        .clicked()
                                    {
                                        picked_cat = Some(q);
                                    }
                                }
                                if let Some(q) = picked_cat {
                                    self.search_query = q.to_string();
                                    self.start_online_search();
                                }
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.search_query)
                                        .desired_width(340.0)
                                        .hint_text("Search e.g. cyberpunk, space, anime, nature"),
                                );
                                if ui
                                    .add_enabled(
                                        !self.online_busy,
                                        egui::Button::new("Search").fill(accent).rounding(6.0),
                                    )
                                    .clicked()
                                {
                                    self.start_online_search();
                                }
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.direct_url)
                                        .desired_width(340.0)
                                        .hint_text("Or paste direct .mp4 / .webm URL"),
                                );
                                if ui
                                    .add_enabled(
                                        !self.online_busy && !self.direct_url.trim().is_empty(),
                                        egui::Button::new("Download & Apply").rounding(6.0),
                                    )
                                    .clicked()
                                {
                                    let u = self.direct_url.trim().to_string();
                                    self.start_online_download(u, "custom_url".to_string());
                                }
                            });
                        });

                    ui.add_space(12.0);
                    egui::Frame::none()
                        .fill(card_bg)
                        .stroke(Stroke::new(1.0, border_col))
                        .rounding(12.0)
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            if self.online_busy {
                                ui.label("Loading...");
                            } else if self.online_items.is_empty() {
                                ui.label("No results yet. Click Search above.");
                            } else {
                                let items_clone = self.online_items.clone();
                                let mut dl_req: Option<(String, String)> = None;
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    for item in &items_clone {
                                        let tex = self.get_or_load_online_thumb(
                                            ctx,
                                            &item.id,
                                            &item.thumb_url,
                                        );
                                        egui::Frame::none()
                                            .fill(Color32::from_rgb(36, 40, 50))
                                            .stroke(Stroke::new(1.0, Color32::from_rgb(50, 55, 68)))
                                            .rounding(8.0)
                                            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    if let Some(t) = tex {
                                                        ui.add(
                                                            egui::Image::new(&t)
                                                                .fit_to_exact_size(Vec2::new(112.0, 63.0))
                                                                .rounding(6.0),
                                                        );
                                                    } else {
                                                        let (rect, _) = ui.allocate_exact_size(
                                                            Vec2::new(112.0, 63.0),
                                                            egui::Sense::hover(),
                                                        );
                                                        ui.painter().rect_filled(
                                                            rect,
                                                            6.0,
                                                            Color32::from_rgb(24, 27, 34),
                                                        );
                                                    }
                                                    ui.add_space(10.0);
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(&item.title)
                                                                .size(14.0)
                                                                .strong()
                                                                .color(Color32::WHITE),
                                                        );
                                                        if !item.category.is_empty() {
                                                            ui.label(
                                                                RichText::new(&item.category)
                                                                    .size(11.0)
                                                                    .color(Color32::from_rgb(96, 165, 250)),
                                                            );
                                                        }
                                                    });
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if ui
                                                                .add(
                                                                    egui::Button::new("Download & Apply")
                                                                        .fill(accent)
                                                                        .min_size(Vec2::new(125.0, 30.0))
                                                                        .rounding(6.0),
                                                                )
                                                                .clicked()
                                                            {
                                                                dl_req = Some((
                                                                    item.mp4_url.clone(),
                                                                    item.id.clone(),
                                                                ));
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(6.0);
                                    }
                                });
                                if let Some((u, id)) = dl_req {
                                    self.start_online_download(u, id);
                                }
                            }
                        });
                    return;
                }

                // Settings + Multi-Monitor Card
                egui::Frame::none()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0, border_col))
                    .rounding(12.0)
                    .inner_margin(14.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Smart Auto-Pause, iGPU & Display Mode")
                                .size(15.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(8.0);

                        let mut changed = false;
                        ui.columns(2, |cols| {
                            changed |= toggle_row(
                                &mut cols[0],
                                "Pause on Fullscreen / Maximized",
                                &mut self.config.auto_pause_fullscreen,
                            );
                            cols[0].add_space(6.0);
                            changed |= toggle_row(
                                &mut cols[0],
                                "Smart 1080p iGPU Cache (FFmpeg)",
                                &mut self.config.smart_downscale,
                            );
                            cols[0].add_space(6.0);
                            if toggle_row(
                                &mut cols[0],
                                "Per-Monitor Independent Mode",
                                &mut self.config.per_monitor,
                            ) {
                                changed = true;
                                notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                                notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
                            }

                            changed |= toggle_row(
                                &mut cols[1],
                                "Pause on Battery / Power Saver",
                                &mut self.config.auto_pause_battery,
                            );
                            cols[1].add_space(6.0);
                            if toggle_row(
                                &mut cols[1],
                                "Start with Windows",
                                &mut self.config.start_with_windows,
                            ) {
                                set_startup(self.config.start_with_windows);
                                changed = true;
                            }
                            cols[1].add_space(6.0);
                            if self.config.per_monitor && !self.monitors.is_empty() {
                                cols[1].horizontal(|ui| {
                                    ui.label(RichText::new("Target Display:").size(13.0));
                                    for (idx, m) in self.monitors.iter().enumerate() {
                                        let lbl = format!("Display {}", idx + 1);
                                        if ui
                                            .selectable_label(self.selected_monitor == idx, lbl)
                                            .clicked()
                                        {
                                            self.selected_monitor = idx;
                                        }
                                        let _ = &m.name;
                                    }
                                });
                            }
                        });

                        if changed {
                            self.config.save();
                            notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                        }
                    });

                ui.add_space(12.0);

                // Interactive Shaders Card
                egui::Frame::none()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0, border_col))
                    .rounding(12.0)
                    .inner_margin(14.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Interactive D3D11 Shaders (Mouse + Audio Reactive)")
                                    .size(14.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mut picked_shader: Option<&str> = None;
                                for s in SHADERS.iter().rev() {
                                    let active = self.config.active_shader.as_deref() == Some(*s);
                                    let btn = egui::Button::new(
                                        RichText::new(*s).size(12.0).color(Color32::WHITE),
                                    )
                                    .fill(if active {
                                        accent
                                    } else {
                                        Color32::from_rgb(42, 47, 60)
                                    })
                                    .rounding(6.0);
                                    if ui.add(btn).clicked() {
                                        picked_shader = Some(*s);
                                    }
                                }
                                if let Some(s) = picked_shader {
                                    self.apply_shader(s);
                                }
                            });
                        });
                    });

                ui.add_space(12.0);

                // Wallpaper Library Card with Thumbnails
                egui::Frame::none()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0, border_col))
                    .rounding(12.0)
                    .inner_margin(14.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Wallpaper Library")
                                .size(15.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(8.0);

                        if self.config.recent_wallpapers.is_empty() {
                            ui.label(
                                RichText::new("No videos yet. Click '+ Select Video' or 'Online Discover'.")
                                    .color(Color32::from_rgb(156, 163, 175)),
                            );
                        } else {
                            let paths = self.config.recent_wallpapers.clone();
                            let mut to_apply: Option<String> = None;

                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for path in &paths {
                                    let is_active = self.config.active_shader.is_none()
                                        && self.config.wallpaper_path.as_deref()
                                            == Some(path.as_str());
                                    let item_bg = if is_active {
                                        Color32::from_rgb(35, 48, 72)
                                    } else {
                                        Color32::from_rgb(36, 40, 50)
                                    };
                                    let item_stroke = if is_active {
                                        Stroke::new(1.0, accent)
                                    } else {
                                        Stroke::new(1.0, Color32::from_rgb(50, 55, 68))
                                    };

                                    let tex = self.get_or_load_thumb(ctx, path);

                                    egui::Frame::none()
                                        .fill(item_bg)
                                        .stroke(item_stroke)
                                        .rounding(8.0)
                                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                if let Some(t) = tex {
                                                    ui.add(
                                                        egui::Image::new(&t)
                                                            .fit_to_exact_size(Vec2::new(96.0, 54.0))
                                                            .rounding(6.0),
                                                    );
                                                } else {
                                                    let (rect, _) = ui.allocate_exact_size(
                                                        Vec2::new(96.0, 54.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        6.0,
                                                        Color32::from_rgb(24, 27, 34),
                                                    );
                                                }
                                                ui.add_space(10.0);

                                                let name = Path::new(path)
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().into_owned())
                                                    .unwrap_or_else(|| path.clone());
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        RichText::new(name)
                                                            .size(14.0)
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    );
                                                    ui.label(
                                                        RichText::new(path)
                                                            .size(11.0)
                                                            .color(Color32::from_rgb(148, 163, 184)),
                                                    );
                                                });

                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if is_active {
                                                            ui.label(
                                                                RichText::new("ACTIVE")
                                                                    .size(11.0)
                                                                    .strong()
                                                                    .color(Color32::from_rgb(
                                                                        96, 165, 250,
                                                                    )),
                                                            );
                                                        } else if ui
                                                            .add(
                                                                egui::Button::new("Apply")
                                                                    .min_size(Vec2::new(72.0, 28.0))
                                                                    .rounding(6.0),
                                                            )
                                                            .clicked()
                                                        {
                                                            to_apply = Some(path.clone());
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(6.0);
                                }
                            });

                            if let Some(p) = to_apply {
                                self.apply_wallpaper(p);
                            }
                        }
                    });
            });
    }
}

fn toggle_row(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if toggle_switch(ui, value).clicked() {
            changed = true;
        }
        ui.add_space(6.0);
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
        let bg = if *on {
            Color32::from_rgb(59, 130, 246)
        } else {
            Color32::from_rgb(65, 71, 86)
        };
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, bg);
        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        ui.painter().circle_filled(
            egui::pos2(circle_x, rect.center().y),
            radius - 2.5,
            Color32::WHITE,
        );
    }
    response
}
