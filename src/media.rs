use std::path::Path;
use windows::core::{implement, w, Interface, BSTR};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFDXGIDeviceManager, IMFMediaEngine,
    IMFMediaEngineClassFactory, IMFMediaEngineNotify, IMFMediaEngineNotify_Impl,
    MFCreateAttributes, MFCreateDXGIDeviceManager, MFStartup, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_PLAYBACK_HWND,
    MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetClientRect, SetWindowPos, HWND_TOP, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, WINDOW_EX_STYLE, WS_CHILD, WS_VISIBLE,
};

#[implement(IMFMediaEngineNotify)]
struct MediaEngineNotify;

impl IMFMediaEngineNotify_Impl for MediaEngineNotify_Impl {
    fn EventNotify(&self, _event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct NativeMediaPlayer {
    engines: [Option<IMFMediaEngine>; 2],
    child_hwnds: [Option<HWND>; 2],
    active_idx: usize,
    dxgi_mgr: Option<IMFDXGIDeviceManager>,
    host_hwnd: HWND,
    is_paused: bool,
    speed: f32,
}

unsafe fn create_dxgi_manager() -> Option<IMFDXGIDeviceManager> {
    let mut device: Option<ID3D11Device> = None;
    let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        HMODULE::default(),
        flags,
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        None,
    )
    .is_err()
    {
        let _ = D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        );
    }
    let dev = device?;
    if let Ok(mt) = dev.cast::<ID3D11Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    }
    let mut reset_token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    if MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr).is_ok() {
        if let Some(ref m) = mgr {
            let _ = m.ResetDevice(&dev, reset_token);
        }
    }
    mgr
}

unsafe fn create_child_surface(parent: HWND) -> Option<HWND> {
    let mut rc = RECT::default();
    let _ = GetClientRect(parent, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("STATIC"),
        w!(""),
        WS_CHILD | WS_VISIBLE,
        0,
        0,
        w,
        h,
        parent,
        None,
        hinst,
        None,
    )
    .ok()
}

unsafe fn build_engine(
    hwnd: HWND,
    dxgi_mgr: &Option<IMFDXGIDeviceManager>,
    url: &str,
    speed: f32,
    muted: bool,
    volume: f32,
) -> Option<IMFMediaEngine> {
    let factory: IMFMediaEngineClassFactory =
        CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let mut attrs: Option<IMFAttributes> = None;
    if MFCreateAttributes(&mut attrs, 4).is_err() {
        return None;
    }
    let attrs = attrs?;
    let notify: IMFMediaEngineNotify = MediaEngineNotify.into();
    let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify);
    let _ = attrs.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, hwnd.0 as usize as u64);
    let _ = attrs.SetUINT32(
        &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
        DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
    );
    if let Some(ref mgr) = dxgi_mgr {
        let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, mgr);
    }

    let engine = factory.CreateInstance(0, &attrs).ok()?;
    let _ = engine.SetLoop(true);
    let _ = engine.SetMuted(muted);
    let _ = engine.SetVolume(volume.clamp(0.0, 1.0) as f64);

    let bstr = BSTR::from(url);
    if engine.SetSource(&bstr).is_err() || engine.Play().is_err() {
        let _ = engine.Shutdown();
        return None;
    }
    let _ = engine.SetPlaybackRate(speed.clamp(0.25, 2.0) as f64);
    Some(engine)
}

impl NativeMediaPlayer {
    pub fn new(host_hwnd: HWND) -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = MFStartup(MF_VERSION, 0);
        }
        let dxgi_mgr = unsafe { create_dxgi_manager() };
        let child_a = unsafe { create_child_surface(host_hwnd) };
        let child_b = unsafe { create_child_surface(host_hwnd) };
        Self {
            engines: [None, None],
            child_hwnds: [child_a, child_b],
            active_idx: 0,
            dxgi_mgr,
            host_hwnd,
            is_paused: false,
            speed: 1.0,
        }
    }

    /// Dual-Engine Ping-Pong Pre-Roll for local files -> 0ms gapless looping.
    pub fn start(&mut self, video_path: &str, speed: f32, muted: bool, volume: f32) -> bool {
        let is_http = video_path.starts_with("http://") || video_path.starts_with("https://");
        if !is_http && !Path::new(video_path).exists() {
            return false;
        }
        let url = if is_http {
            video_path.to_string()
        } else {
            format!("file:///{}", video_path.replace('\\', "/"))
        };
        self.speed = speed.clamp(0.25, 2.0);

        unsafe {
            let hwnd_a = self.child_hwnds[0].unwrap_or(self.host_hwnd);
            let Some(eng_a) = build_engine(hwnd_a, &self.dxgi_mgr, &url, self.speed, muted, volume) else {
                return false;
            };

            // Pre-roll standby engine B at frame 0 for local files
            let eng_b = if !is_http {
                let hwnd_b = self.child_hwnds[1].unwrap_or(self.host_hwnd);
                if let Some(eb) = build_engine(hwnd_b, &self.dxgi_mgr, &url, self.speed, true, 0.0) {
                    let _ = eb.Pause();
                    let _ = eb.SetCurrentTime(0.0);
                    Some(eb)
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(ha) = self.child_hwnds[0] {
                let _ = SetWindowPos(ha, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }

            if let Some(old0) = self.engines[0].take() {
                let _ = old0.Shutdown();
            }
            if let Some(old1) = self.engines[1].take() {
                let _ = old1.Shutdown();
            }

            self.engines = [Some(eng_a), eng_b];
            self.active_idx = 0;
            self.is_paused = false;
            true
        }
    }

    /// Ping-Pong swap just before EOF so frame 0 is already decoded on the standby surface.
    pub fn tick_loop(&mut self) {
        if self.is_paused {
            return;
        }
        let cur_idx = self.active_idx;
        let next_idx = 1 - cur_idx;
        let Some(ref cur_eng) = self.engines[cur_idx] else {
            return;
        };

        unsafe {
            let dur = cur_eng.GetDuration();
            if !(dur.is_finite() && dur > 0.5) {
                return;
            }
            let cur = cur_eng.GetCurrentTime();
            if !(cur.is_finite() && cur >= dur - 0.08) {
                return;
            }

            if let Some(ref next_eng) = self.engines[next_idx] {
                let _ = next_eng.SetPlaybackRate(self.speed as f64);
                let _ = next_eng.Play();
                if let Some(next_hwnd) = self.child_hwnds[next_idx] {
                    let _ = SetWindowPos(
                        next_hwnd,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                let _ = cur_eng.Pause();
                let _ = cur_eng.SetCurrentTime(0.0);
                self.active_idx = next_idx;
            } else {
                let _ = cur_eng.SetCurrentTime(0.0);
            }
        }
    }

    pub fn stop(&mut self) {
        for eng in &mut self.engines {
            if let Some(e) = eng.take() {
                unsafe {
                    let _ = e.Shutdown();
                }
            }
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if let Some(ref engine) = self.engines[self.active_idx] {
            unsafe {
                if paused {
                    let _ = engine.Pause();
                } else {
                    let _ = engine.Play();
                }
            }
            self.is_paused = paused;
        }
    }

    pub fn toggle_pause(&mut self) {
        self.set_paused(!self.is_paused);
    }

    pub fn set_playback_speed(&mut self, speed: f32) {
        self.speed = speed.clamp(0.25, 2.0);
        for eng in &self.engines {
            if let Some(ref e) = eng {
                unsafe {
                    let _ = e.SetPlaybackRate(self.speed as f64);
                }
            }
        }
    }

    pub fn set_audio(&mut self, muted: bool, volume: f32) {
        if let Some(ref engine) = self.engines[self.active_idx] {
            unsafe {
                let _ = engine.SetMuted(muted);
                let _ = engine.SetVolume(volume.clamp(0.0, 1.0) as f64);
            }
        }
    }

    pub fn seek_to(&self, seconds: f64) {
        if let Some(ref engine) = self.engines[self.active_idx] {
            unsafe {
                let dur = engine.GetDuration();
                let target = if dur.is_finite() && dur > 0.0 {
                    seconds.clamp(0.0, (dur - 0.25).max(0.0))
                } else {
                    seconds.max(0.0)
                };
                let _ = engine.SetCurrentTime(target);
            }
        }
    }

    pub fn get_position(&self) -> (f64, f64, bool) {
        if let Some(ref engine) = self.engines[self.active_idx] {
            unsafe {
                let cur = engine.GetCurrentTime();
                let dur = engine.GetDuration();
                return (
                    if cur.is_finite() { cur.max(0.0) } else { 0.0 },
                    if dur.is_finite() { dur.max(0.0) } else { 0.0 },
                    self.is_paused,
                );
            }
        }
        (0.0, 0.0, self.is_paused)
    }
}

impl Drop for NativeMediaPlayer {
    fn drop(&mut self) {
        self.stop();
        for h in &mut self.child_hwnds {
            if let Some(hwnd) = h.take() {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
    }
}
