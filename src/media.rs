use windows::core::{implement, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
    IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MFCreateAttributes, MFStartup,
    MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_PLAYBACK_HWND, MF_VERSION,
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
    host_hwnd: HWND,
    is_paused: bool,
}

impl NativeMediaPlayer {
    pub fn new(host_hwnd: HWND) -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = MFStartup(MF_VERSION, 0);
        }
        Self {
            engine: None,
            host_hwnd,
            is_paused: false,
        }
    }

    pub fn start(&mut self, video_path: &str) {
        self.stop();

        unsafe {
            let Ok(factory): Result<IMFMediaEngineClassFactory, _> =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };

            let mut attrs: Option<IMFAttributes> = None;
            if MFCreateAttributes(&mut attrs, 2).is_err() {
                return;
            }
            let Some(attrs) = attrs else {
                return;
            };

            let notify: IMFMediaEngineNotify = MediaEngineNotify.into();
            let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify);
            let _ = attrs.SetUINT64(
                &MF_MEDIA_ENGINE_PLAYBACK_HWND,
                self.host_hwnd.0 as usize as u64,
            );

            let Ok(engine) = factory.CreateInstance(0, &attrs) else {
                return;
            };

            let _ = engine.SetLoop(true);
            let _ = engine.SetMuted(true);

            let url = format!("file:///{}", video_path.replace('\\', "/"));
            let bstr = BSTR::from(&url);
            let _ = engine.SetSource(&bstr);
            let _ = engine.Play();

            self.is_paused = false;
            self.engine = Some(engine);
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
}

impl Drop for NativeMediaPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}
