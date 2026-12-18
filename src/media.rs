use std::path::Path;
use windows::core::{implement, Interface, BSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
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

#[implement(IMFMediaEngineNotify)]
struct MediaEngineNotify;

impl IMFMediaEngineNotify_Impl for MediaEngineNotify_Impl {
    fn EventNotify(&self, _event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct NativeMediaPlayer {
    engine: Option<IMFMediaEngine>,
    dxgi_mgr: Option<IMFDXGIDeviceManager>,
    host_hwnd: HWND,
    is_paused: bool,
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

impl NativeMediaPlayer {
    pub fn new(host_hwnd: HWND) -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = MFStartup(MF_VERSION, 0);
        }
        let dxgi_mgr = unsafe { create_dxgi_manager() };
        Self {
            engine: None,
            dxgi_mgr,
            host_hwnd,
            is_paused: false,
        }
    }

    /// Safe-swap: builds and starts the new MediaEngine before shutting down the old one.
    pub fn start(&mut self, video_path: &str, speed: f32, muted: bool, volume: f32) -> bool {
        let is_http = video_path.starts_with("http://") || video_path.starts_with("https://");
        if !is_http && !Path::new(video_path).exists() {
            return false;
        }

        unsafe {
            let Ok(factory): Result<IMFMediaEngineClassFactory, _> =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
            else {
                return false;
            };

            let mut attrs: Option<IMFAttributes> = None;
            if MFCreateAttributes(&mut attrs, 5).is_err() {
                return false;
            }
            let Some(attrs) = attrs else {
                return false;
            };

            let notify: IMFMediaEngineNotify = MediaEngineNotify.into();
            let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify);
            let _ = attrs.SetUINT64(
                &MF_MEDIA_ENGINE_PLAYBACK_HWND,
                self.host_hwnd.0 as usize as u64,
            );
            let _ = attrs.SetUINT32(
                &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            );
            if let Some(ref mgr) = self.dxgi_mgr {
                let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, mgr);
            }

            let Ok(new_engine) = factory.CreateInstance(0, &attrs) else {
                return false;
            };

            let _ = new_engine.SetLoop(true);
            let _ = new_engine.SetMuted(muted);
            let _ = new_engine.SetVolume(volume.clamp(0.0, 1.0) as f64);

            let url = if is_http {
                video_path.to_string()
            } else {
                format!("file:///{}", video_path.replace('\\', "/"))
            };
            let bstr = BSTR::from(&url);
            if new_engine.SetSource(&bstr).is_err() || new_engine.Play().is_err() {
                let _ = new_engine.Shutdown();
                return false;
            }
            let _ = new_engine.SetPlaybackRate(speed.clamp(0.25, 2.0) as f64);

            if let Some(old_engine) = self.engine.take() {
                let _ = old_engine.Shutdown();
            }

            self.is_paused = false;
            self.engine = Some(new_engine);
            true
        }
    }

    /// Pre-end seek avoids Media Foundation's ENDED pipeline teardown pause on loop.
    pub fn tick_loop(&self) {
        if self.is_paused {
            return;
        }
        if let Some(ref engine) = self.engine {
            unsafe {
                let dur = engine.GetDuration();
                if dur.is_finite() && dur > 0.5 {
                    let cur = engine.GetCurrentTime();
                    if cur.is_finite() && cur >= dur - 0.18 {
                        let _ = engine.SetCurrentTime(0.0);
                    }
                }
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(engine) = self.engine.take() {
            unsafe {
                let _ = engine.Shutdown();
            }
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if let Some(ref engine) = self.engine {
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
        if let Some(ref engine) = self.engine {
            unsafe {
                let _ = engine.SetPlaybackRate(speed.clamp(0.25, 2.0) as f64);
            }
        }
    }

    pub fn set_audio(&mut self, muted: bool, volume: f32) {
        if let Some(ref engine) = self.engine {
            unsafe {
                let _ = engine.SetMuted(muted);
                let _ = engine.SetVolume(volume.clamp(0.0, 1.0) as f64);
            }
        }
    }

    pub fn seek_to(&self, seconds: f64) {
        if let Some(ref engine) = self.engine {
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
        if let Some(ref engine) = self.engine {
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
    }
}
