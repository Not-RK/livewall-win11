use crate::desktop::create_wallpaper_host;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetDC, ReleaseDC, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics,
    PostQuitMessage, RegisterClassW, SetTimer, SetWindowPos, TranslateMessage, HWND_TOP, MSG,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_TIMER, WNDCLASSW,
};

const BUF_W: i32 = 384;
const BUF_H: i32 = 216;

struct ShaderRenderer {
    name: String,
    start: Instant,
    meter: Option<IAudioMeterInformation>,
    smooth_audio: f32,
    pixels: Vec<u32>,
}

static mut RENDERER: Option<ShaderRenderer> = None;

impl ShaderRenderer {
    fn new(name: String) -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let meter = unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .ok()
                .and_then(|en| en.GetDefaultAudioEndpoint(eRender, eConsole).ok())
                .and_then(|dev| dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok())
        };
        Self {
            name,
            start: Instant::now(),
            meter,
            smooth_audio: 0.0,
            pixels: vec![0; (BUF_W * BUF_H) as usize],
        }
    }

    fn update_frame(&mut self) {
        let raw_peak = self
            .meter
            .as_ref()
            .and_then(|m| unsafe { m.GetPeakValue().ok() })
            .unwrap_or(0.0);
        self.smooth_audio = self.smooth_audio * 0.8 + raw_peak * 0.2;

        let (mx, my) = unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as f32;
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as f32;
            ((pt.x as f32 / vw).clamp(0.0, 1.0), (pt.y as f32 / vh).clamp(0.0, 1.0))
        };

        let t = self.start.elapsed().as_secs_f32();
        let a = self.smooth_audio;

        match self.name.as_str() {
            "Synthwave Grid" => render_synthwave(&mut self.pixels, t, mx, my, a),
            "Aurora Pulse" => render_aurora(&mut self.pixels, t, mx, my, a),
            _ => render_nebula(&mut self.pixels, t, mx, my, a),
        }
    }
}

#[inline]
fn pack_rgb(r: f32, g: f32, b: f32) -> u32 {
    let ri = (r.clamp(0.0, 1.0) * 255.0) as u32;
    let gi = (g.clamp(0.0, 1.0) * 255.0) as u32;
    let bi = (b.clamp(0.0, 1.0) * 255.0) as u32;
    (ri << 16) | (gi << 8) | bi
}

fn render_nebula(buf: &mut [u32], t: f32, mx: f32, my: f32, audio: f32) {
    let aspect = BUF_W as f32 / BUF_H as f32;
    let m_dx = (mx - 0.5) * aspect;
    let m_dy = my - 0.5;
    let orbs = [
        (0.32 * (t * 0.30 + 0.0).sin() + m_dx * 0.14, 0.32 * (t * 0.25 + 0.0).cos() + m_dy * 0.14, 0.22, 0.50, 0.96),
        (0.32 * (t * 0.41 + 1.7).sin() + m_dx * 0.17, 0.32 * (t * 0.34 + 2.1).cos() + m_dy * 0.17, 0.66, 0.33, 0.97),
        (0.32 * (t * 0.52 + 3.4).sin() + m_dx * 0.20, 0.32 * (t * 0.43 + 4.2).cos() + m_dy * 0.20, 0.92, 0.28, 0.60),
    ];
    let boost = 0.038 + audio * 0.045;

    for y in 0..BUF_H {
        let py = (y as f32 / BUF_H as f32) - 0.5;
        let row = (y * BUF_W) as usize;
        for x in 0..BUF_W {
            let px = ((x as f32 / BUF_W as f32) - 0.5) * aspect;
            let mut r = 0.02_f32;
            let mut g = 0.03_f32;
            let mut b = 0.07_f32;
            for &(ox, oy, tr, tg, tb) in &orbs {
                let dx = px - ox;
                let dy = py - oy;
                let glow = boost / (dx * dx + dy * dy + 0.025);
                r += tr * glow * 0.38;
                g += tg * glow * 0.38;
                b += tb * glow * 0.38;
            }
            buf[row + x as usize] = pack_rgb(r, g, b);
        }
    }
}

fn render_synthwave(buf: &mut [u32], t: f32, mx: f32, my: f32, audio: f32) {
    let aspect = BUF_W as f32 / BUF_H as f32;
    let hy = 0.52 + (my - 0.5) * 0.06;
    let sun_x = 0.5 + (mx - 0.5) * 0.08;
    let sun_y = hy - 0.06;
    let r_sun = 0.17 + audio * 0.035;

    for y in 0..BUF_H {
        let uv_y = y as f32 / BUF_H as f32;
        let row = (y * BUF_W) as usize;
        for x in 0..BUF_W {
            let uv_x = x as f32 / BUF_W as f32;
            if uv_y < hy {
                let sky_t = (uv_y / hy).clamp(0.0, 1.0);
                let mut r = 0.04 + 0.14 * sky_t;
                let mut g = 0.02 + 0.02 * sky_t;
                let mut b = 0.10 + 0.14 * sky_t;

                let dx = (uv_x - sun_x) * aspect;
                let dy = uv_y - sun_y;
                if dx * dx + dy * dy < r_sun * r_sun {
                    let stripe = if ((uv_y - sun_y) * 28.0 - t * 0.4).fract().abs() > 0.18 { 1.0 } else { 0.35 };
                    let st = ((uv_y - (sun_y - r_sun)) / (r_sun * 2.0)).clamp(0.0, 1.0);
                    r = (0.98 - 0.03 * st) * stripe;
                    g = (0.45 - 0.27 * st) * stripe;
                    b = (0.09 + 0.36 * st) * stripe;
                }
                buf[row + x as usize] = pack_rgb(r, g, b);
            } else {
                let z = (uv_y - hy).max(0.004);
                let gx = ((uv_x - sun_x) / z * 0.45).fract().abs() - 0.5;
                let gy = ((1.0 / z + t * 2.2) * 0.35).fract().abs() - 0.5;
                let grid = if gx.abs() < 0.04 || gy.abs() < 0.05 {
                    (z * 4.5).clamp(0.0, 1.0) * (0.7 + audio * 0.8)
                } else {
                    0.0
                };
                buf[row + x as usize] = pack_rgb(0.04 + 0.92 * grid, 0.02 + 0.28 * grid, 0.09 + 0.60 * grid);
            }
        }
    }
}

fn render_aurora(buf: &mut [u32], t: f32, mx: f32, my: f32, audio: f32) {
    let bands = [
        (0.06_f32, 0.78_f32, 0.55_f32),
        (0.22, 0.74, 0.97),
        (0.55, 0.36, 0.96),
    ];
    for y in 0..BUF_H {
        let uv_y = y as f32 / BUF_H as f32;
        let row = (y * BUF_W) as usize;
        for x in 0..BUF_W {
            let uv_x = x as f32 / BUF_W as f32;
            let mut r = 0.02_f32;
            let mut g = 0.04_f32;
            let mut b = 0.08_f32;
            for (i, &(tr, tg, tb)) in bands.iter().enumerate() {
                let fi = i as f32;
                let wave = (uv_x * (4.0 + fi) + t * (0.5 + fi * 0.18) + mx * 3.0).sin() * (0.08 + audio * 0.08);
                let yc = 0.35 + fi * 0.13 + (my - 0.5) * 0.08 + wave;
                let band = (-(uv_y - yc).abs() * (14.0 - audio * 4.0)).exp();
                r += tr * band * (0.55 + audio * 0.6);
                g += tg * band * (0.55 + audio * 0.6);
                b += tb * band * (0.55 + audio * 0.6);
            }
            buf[row + x as usize] = pack_rgb(r, g, b);
        }
    }
}

unsafe fn blit_renderer(hwnd: HWND, hdc: windows::Win32::Graphics::Gdi::HDC) {
    if let Some(ref ren) = RENDERER {
        let mut rc = windows::Win32::Foundation::RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: BUF_W,
                biHeight: -BUF_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        StretchDIBits(
            hdc,
            0,
            0,
            (rc.right - rc.left).max(1),
            (rc.bottom - rc.top).max(1),
            0,
            0,
            BUF_W,
            BUF_H,
            Some(ren.pixels.as_ptr() as *const _),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}

unsafe extern "system" fn shader_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER if wparam.0 == 1 => {
            if let Some(ref mut ren) = RENDERER {
                ren.update_frame();
            }
            let hdc = GetDC(hwnd);
            if !hdc.0.is_null() {
                blit_renderer(hwnd, hdc);
                let _ = ReleaseDC(hwnd, hdc);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            blit_renderer(hwnd, hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_shader(shader_name: String) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("LiveWallGdiShaderHost");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(shader_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let Some(host_hwnd) = create_wallpaper_host(class_name) else {
            return;
        };
        let _ = SetWindowPos(
            host_hwnd,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let mut ren = ShaderRenderer::new(shader_name);
        ren.update_frame();
        RENDERER = Some(ren);
        SetTimer(host_hwnd, 1, 33, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        RENDERER = None;
    }
}
