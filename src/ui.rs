use crate::config::{set_startup, AppConfig};
use crate::ffmpeg;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2};
use std::path::Path;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

pub const WM_UI_PLAY_PAUSE: u32 = 0x8000 + 20;
pub const WM_UI_RELOAD_CONFIG: u32 = 0x8000 + 21;
pub const WM_UI_APPLY_WALLPAPER: u32 = 0x8000 + 22;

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
            .with_inner_size([780.0, 540.0])
            .with_min_inner_size([560.0, 420.0]),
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
        Self {
            config,
            status_note: "Native Windows Media Foundation · iGPU Accelerated".to_string(),
        }
    }

    fn apply_wallpaper(&mut self, path: String) {
        self.config.wallpaper_path = Some(path.clone());
        self.config.add_recent(&path);
        self.config.save();
        notify_daemon(WM_UI_RELOAD_CONFIG, 0);
        notify_daemon(WM_UI_APPLY_WALLPAPER, 0);
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(path);
        self.status_note = format!("Applied: {name}");
    }
}

impl eframe::App for LiveWallApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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
                        ui.label(
                            RichText::new("LiveWall")
                                .size(22.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new("Windows 11 Native Video Wallpaper")
                                .size(12.0)
                                .color(Color32::from_rgb(156, 163, 175)),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let clear_btn = egui::Button::new(
                            RichText::new("Clear Cache").color(Color32::from_rgb(229, 231, 235)),
                        )
                        .min_size(Vec2::new(100.0, 34.0))
                        .rounding(8.0);
                        if ui.add(clear_btn).clicked() {
                            let n = ffmpeg::clear_cache();
                            self.status_note = format!("Cleared {n} cached 1080p file(s)");
                        }

                        let pp_btn = egui::Button::new(
                            RichText::new("Play / Pause").color(Color32::WHITE),
                        )
                        .min_size(Vec2::new(105.0, 34.0))
                        .rounding(8.0);
                        if ui.add(pp_btn).clicked() {
                            notify_daemon(WM_UI_PLAY_PAUSE, 0);
                        }

                        let add_btn = egui::Button::new(
                            RichText::new("+ Select Video").color(Color32::WHITE).strong(),
                        )
                        .fill(accent)
                        .min_size(Vec2::new(130.0, 34.0))
                        .rounding(8.0);
                        if ui.add(add_btn).clicked() {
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
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&self.status_note)
                            .size(12.0)
                            .color(Color32::from_rgb(156, 163, 175)),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(18, 20, 26))
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .show(ctx, |ui| {
                // Settings Card
                egui::Frame::none()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0, border_col))
                    .rounding(12.0)
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Smart Auto-Pause & iGPU Optimization")
                                .size(15.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(10.0);

                        let mut changed = false;
                        ui.columns(2, |cols| {
                            changed |= toggle_row(
                                &mut cols[0],
                                "Pause on Fullscreen / Maximized",
                                &mut self.config.auto_pause_fullscreen,
                            );
                            cols[0].add_space(8.0);
                            changed |= toggle_row(
                                &mut cols[0],
                                "Smart 1080p iGPU Cache (FFmpeg)",
                                &mut self.config.smart_downscale,
                            );

                            changed |= toggle_row(
                                &mut cols[1],
                                "Pause on Battery / Power Saver",
                                &mut self.config.auto_pause_battery,
                            );
                            cols[1].add_space(8.0);
                            if toggle_row(
                                &mut cols[1],
                                "Start with Windows",
                                &mut self.config.start_with_windows,
                            ) {
                                set_startup(self.config.start_with_windows);
                                changed = true;
                            }
                        });

                        if changed {
                            self.config.save();
                            notify_daemon(WM_UI_RELOAD_CONFIG, 0);
                        }
                    });

                ui.add_space(16.0);

                // Wallpaper Library Card
                egui::Frame::none()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0, border_col))
                    .rounding(12.0)
                    .inner_margin(16.0)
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
                                RichText::new("No wallpapers added yet. Click '+ Select Video' above to get started.")
                                    .color(Color32::from_rgb(156, 163, 175)),
                            );
                        } else {
                            let mut to_apply: Option<String> = None;
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for path in &self.config.recent_wallpapers {
                                    let is_active =
                                        self.config.wallpaper_path.as_deref() == Some(path.as_str());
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

                                    egui::Frame::none()
                                        .fill(item_bg)
                                        .stroke(item_stroke)
                                        .rounding(8.0)
                                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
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
                                                                    .color(Color32::from_rgb(96, 165, 250)),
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
