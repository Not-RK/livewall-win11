use crate::desktop::find_desktop_workerw;
use eframe::egui::{self, Color32, Pos2, Stroke};
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, GetSystemMetrics, SetParent, SetWindowPos, HWND_BOTTOM,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE,
    SWP_SHOWWINDOW,
};

struct AudioMeter {
    meter: Option<IAudioMeterInformation>,
}

impl AudioMeter {
    fn new() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let meter = CoCreateInstance::<_, IMMDeviceEnumerator>(
                &MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            )
            .ok()
            .and_then(|en| en.GetDefaultAudioEndpoint(eRender, eConsole).ok())
            .and_then(|dev| dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok());
            Self { meter }
        }
    }

    fn peak(&self) -> f32 {
        if let Some(ref m) = self.meter {
            unsafe { m.GetPeakValue().unwrap_or(0.0) }
        } else {
            0.0
        }
    }
}

pub fn run_shader(shader_name: String) {
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1280) as f32,
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(720) as f32,
        )
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LiveWallShaderHost")
            .with_decorations(false)
            .with_position([vx, vy])
            .with_inner_size([vw, vh]),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "LiveWallShaderHost",
        options,
        Box::new(move |_cc| Ok(Box::new(ShaderApp::new(shader_name)))),
    );
}

struct ShaderApp {
    name: String,
    start: Instant,
    audio: AudioMeter,
    smooth_audio: f32,
    attached: bool,
}

impl ShaderApp {
    fn new(name: String) -> Self {
        Self {
            name,
            start: Instant::now(),
            audio: AudioMeter::new(),
            smooth_audio: 0.0,
            attached: false,
        }
    }

    fn attach_to_desktop(&mut self) {
        if self.attached {
            return;
        }
        unsafe {
            if let Ok(hwnd) = FindWindowW(None, w!("LiveWallShaderHost")) {
                if !hwnd.0.is_null() {
                    if let Some(parent) = find_desktop_workerw() {
                        let _ = SetParent(hwnd, parent);
                    }
                    let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
                    let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_BOTTOM,
                        0,
                        0,
                        vw,
                        vh,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    self.attached = true;
                }
            }
        }
        let _ = HWND::default();
    }
}

impl eframe::App for ShaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.attach_to_desktop();

        let t = self.start.elapsed().as_secs_f32();
        let raw_peak = self.audio.peak();
        self.smooth_audio = self.smooth_audio * 0.8 + raw_peak * 0.2;

        let (mx, my) = unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as f32;
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as f32;
            ((pt.x as f32 / vw).clamp(0.0, 1.0), (pt.y as f32 / vh).clamp(0.0, 1.0))
        };

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::from_rgb(8, 10, 18)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter_at(rect);

                match self.name.as_str() {
                    "Synthwave Grid" => draw_synthwave(&painter, rect, t, mx, my, self.smooth_audio),
                    "Aurora Pulse" => draw_aurora(&painter, rect, t, mx, my, self.smooth_audio),
                    _ => draw_nebula(&painter, rect, t, mx, my, self.smooth_audio),
                }
            });

        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn draw_nebula(painter: &egui::Painter, rect: egui::Rect, t: f32, mx: f32, my: f32, audio: f32) {
    let w = rect.width();
    let h = rect.height();
    let orbs = [
        (0.28, 0.35, 0.30, Color32::from_rgba_unmultiplied(59, 130, 246, 55), 0.7),
        (0.72, 0.55, 0.34, Color32::from_rgba_unmultiplied(168, 85, 247, 50), 0.9),
        (0.50, 0.65, 0.28, Color32::from_rgba_unmultiplied(236, 72, 153, 45), 1.1),
    ];

    for (i, (bx, by, br, col, spd)) in orbs.iter().enumerate() {
        let px = rect.left() + w * (bx + 0.06 * (t * spd + i as f32).sin() + (mx - 0.5) * 0.08);
        let py = rect.top() + h * (by + 0.06 * (t * spd * 0.8 + i as f32).cos() + (my - 0.5) * 0.08);
        let r = h * br * (1.0 + audio * 0.45);
        for layer in 0..4 {
            let frac = 1.0 - layer as f32 * 0.22;
            painter.circle_filled(Pos2::new(px, py), r * frac, *col);
        }
    }
}

fn draw_synthwave(painter: &egui::Painter, rect: egui::Rect, t: f32, mx: f32, my: f32, audio: f32) {
    let w = rect.width();
    let h = rect.height();
    let horizon_y = rect.top() + h * (0.52 + (my - 0.5) * 0.05);
    let sun_x = rect.left() + w * (0.5 + (mx - 0.5) * 0.06);
    let sun_r = h * (0.17 + audio * 0.04);

    painter.circle_filled(
        Pos2::new(sun_x, horizon_y - sun_r * 0.35),
        sun_r,
        Color32::from_rgb(249, 115, 22),
    );
    painter.rect_filled(
        egui::Rect::from_min_max(Pos2::new(rect.left(), horizon_y), rect.max),
        0.0,
        Color32::from_rgb(14, 10, 28),
    );

    let grid_col = Color32::from_rgba_unmultiplied(236, 72, 153, (120.0 + audio * 120.0) as u8);
    for i in -12..=12 {
        let top_x = sun_x + i as f32 * (w * 0.035);
        let bot_x = sun_x + i as f32 * (w * 0.16);
        painter.line_segment(
            [Pos2::new(top_x, horizon_y), Pos2::new(bot_x, rect.bottom())],
            Stroke::new(1.5, grid_col),
        );
    }

    for row in 0..12 {
        let phase = ((row as f32 / 12.0) + (t * 0.35)) % 1.0;
        let y = horizon_y + (rect.bottom() - horizon_y) * (phase * phase);
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.2, grid_col),
        );
    }
}

fn draw_aurora(painter: &egui::Painter, rect: egui::Rect, t: f32, mx: f32, my: f32, audio: f32) {
    let w = rect.width();
    let h = rect.height();
    let colors = [
        Color32::from_rgba_unmultiplied(16, 185, 129, 75),
        Color32::from_rgba_unmultiplied(56, 189, 248, 65),
        Color32::from_rgba_unmultiplied(139, 92, 246, 55),
    ];

    for (band, col) in colors.iter().enumerate() {
        let mut pts = Vec::with_capacity(40);
        for step in 0..40 {
            let x_norm = step as f32 / 39.0;
            let x = rect.left() + w * x_norm;
            let wave = (x_norm * 5.0 + t * (0.6 + band as f32 * 0.2) + mx * 2.0).sin();
            let y = rect.top()
                + h * (0.35 + band as f32 * 0.12 + (my - 0.5) * 0.08)
                + wave * h * (0.07 + audio * 0.09);
            pts.push(Pos2::new(x, y));
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(26.0 + audio * 20.0, *col),
        ));
    }
}
