use crate::config::find_tool;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows::Win32::Foundation::HWND;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const PIPE_NAME: &str = r"\\.\pipe\mpv-wallpaper";

pub struct MpvPlayer {
    child: Option<Child>,
    host_hwnd: HWND,
}

impl MpvPlayer {
    pub fn new(host_hwnd: HWND) -> Self {
        Self {
            child: None,
            host_hwnd,
        }
    }

    pub fn start(&mut self, video_path: &str) {
        self.stop();

        let mpv_bin = find_tool("mpv");
        let wid = format!("--wid={}", self.host_hwnd.0 as isize);

        // iGPU-optimized flags: vo=gpu + d3d11va + low demuxer cache + panscan=1.0 (fill without black bars)
        let child = Command::new(&mpv_bin)
            .args([
                &wid,
                "--vo=gpu",
                "--gpu-context=d3d11",
                "--hwdec=d3d11va",
                "--no-osc",
                "--no-osd-bar",
                "--no-audio",
                "--no-border",
                "--keepaspect-window=no",
                "--panscan=1.0",
                "--loop-file=inf",
                "--demuxer-max-bytes=16M",
                "--demuxer-max-back-bytes=4M",
                &format!("--input-ipc-server={PIPE_NAME}"),
                video_path,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();

        if let Ok(proc) = child {
            self.child = Some(proc);
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn set_paused(&self, paused: bool) {
        let val = if paused { "true" } else { "false" };
        let cmd = format!("{{\"command\": [\"set_property\", \"pause\", {val}]}}\n");
        self.send_ipc(&cmd);
    }

    pub fn toggle_pause(&self) {
        self.send_ipc("{\"command\": [\"cycle\", \"pause\"]}\n");
    }

    fn send_ipc(&self, payload: &str) {
        if let Ok(mut pipe) = OpenOptions::new().write(true).open(PIPE_NAME) {
            let _ = pipe.write_all(payload.as_bytes());
            let _ = pipe.flush();
        }
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}
