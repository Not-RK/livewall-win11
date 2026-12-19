#[cfg(windows)]
mod imp {
    use crate::config::{app_data_dir, find_tool};
    use serde_json::Value;
    use std::fs::OpenOptions;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::Foundation::HWND;

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    static PIPE_SEQ: AtomicUsize = AtomicUsize::new(1);

pub fn find_mpv() -> Option<String> {
    let local = app_data_dir().join("tools").join("mpv.exe");
    if local.exists() {
        return Some(local.to_string_lossy().into_owned());
    }
    let pf = Path::new(r"C:\Program Files\MPV Player\mpv.exe");
    if pf.exists() {
        return Some(pf.to_string_lossy().into_owned());
    }
    let resolved = find_tool("mpv");
    if resolved != "mpv" && Path::new(&resolved).exists() {
        return Some(resolved);
    }
    if Command::new("mpv.exe")
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Some("mpv.exe".to_string());
    }
    None
}

pub struct MpvPlayer {
    host_hwnd: HWND,
    pipe_name: String,
    child: Option<Child>,
    is_paused: bool,
}

impl MpvPlayer {
    pub fn new(host_hwnd: HWND) -> Self {
        let seq = PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pipe_name = format!(r"\\.\pipe\deskpresent_mpv_{}_{}", std::process::id(), seq);
        Self {
            host_hwnd,
            pipe_name,
            child: None,
            is_paused: false,
        }
    }

    fn send_ipc(&self, json_line: &str) -> Option<String> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.pipe_name)
            .ok()?;
        let msg = format!("{json_line}\n");
        file.write_all(msg.as_bytes()).ok()?;
        let _ = file.flush();
        let mut reader = BufReader::new(file);
        let mut resp = String::new();
        let _ = reader.read_line(&mut resp);
        Some(resp)
    }

    pub fn start(
        &mut self,
        video_path: &str,
        speed: f32,
        muted: bool,
        volume: f32,
        brightness: f32,
        contrast: f32,
        saturation: f32,
    ) -> bool {
        let Some(mpv_bin) = find_mpv() else {
            return false;
        };
        let is_http = video_path.starts_with("http://") || video_path.starts_with("https://");
        if !is_http && !Path::new(video_path).exists() {
            return false;
        }

        // Reuse running mpv instance via IPC if alive
        if let Some(ref mut ch) = self.child {
            if matches!(ch.try_wait(), Ok(None)) {
                let escaped = serde_json::to_string(video_path).unwrap_or_else(|_| format!("\"{video_path}\""));
                if self
                    .send_ipc(&format!("{{\"command\":[\"loadfile\",{escaped},\"replace\"]}}"))
                    .is_some()
                {
                    self.set_playback_speed(speed);
                    self.set_audio(muted, volume);
                    self.set_color_grade(brightness, contrast, saturation);
                    self.set_paused(false);
                    return true;
                }
            }
        }

        self.stop();

        let wid = self.host_hwnd.0 as usize;
        let b_mpv = (brightness.clamp(-0.5, 0.5) * 100.0).round() as i32;
        let c_mpv = ((contrast.clamp(0.5, 2.0) - 1.0) * 100.0).round() as i32;
        let s_mpv = ((saturation.clamp(0.0, 2.0) - 1.0) * 100.0).round() as i32;
        let vol_mpv = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;

        let mut args = vec![
            format!("--wid={wid}"),
            "--no-config".to_string(),
            "--vo=gpu-next".to_string(),
            "--gpu-context=d3d11".to_string(),
            "--hwdec=d3d11va".to_string(),
            "--no-osc".to_string(),
            "--no-osd-bar".to_string(),
            "--no-input-default-bindings".to_string(),
            "--loop-file=inf".to_string(),
            "--panscan=1.0".to_string(),
            "--keep-open=yes".to_string(),
            "--idle=yes".to_string(),
            format!("--input-ipc-server={}", self.pipe_name),
            format!("--speed={:.2}", speed.clamp(0.25, 2.0)),
            format!("--brightness={b_mpv}"),
            format!("--contrast={c_mpv}"),
            format!("--saturation={s_mpv}"),
            format!("--mute={}", if muted { "yes" } else { "no" }),
            format!("--volume={vol_mpv}"),
        ];
        if is_http {
            args.push("--ytdl=no".to_string());
        }
        args.push(video_path.to_string());

        match Command::new(&mpv_bin)
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(ch) => {
                self.child = Some(ch);
                self.is_paused = false;
                true
            }
            Err(_) => false,
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut ch) = self.child.take() {
            let _ = self.send_ipc("{\"command\":[\"quit\"]}");
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.is_paused = paused;
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"set_property\",\"pause\",{paused}]}}"
        ));
    }

    pub fn toggle_pause(&mut self) {
        let next = !self.is_paused;
        self.set_paused(next);
    }

    pub fn set_playback_speed(&mut self, speed: f32) {
        let s = speed.clamp(0.25, 2.0);
        let _ = self.send_ipc(&format!("{{\"command\":[\"set_property\",\"speed\",{s:.2}]}}"));
    }

    pub fn set_audio(&mut self, muted: bool, volume: f32) {
        let v = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"set_property\",\"mute\",{muted}]}}"
        ));
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"set_property\",\"volume\",{v}]}}"
        ));
    }

    pub fn set_color_grade(&self, brightness: f32, contrast: f32, saturation: f32) {
        let b = (brightness.clamp(-0.5, 0.5) * 100.0).round() as i32;
        let c = ((contrast.clamp(0.5, 2.0) - 1.0) * 100.0).round() as i32;
        let s = ((saturation.clamp(0.0, 2.0) - 1.0) * 100.0).round() as i32;
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"set_property\",\"brightness\",{b}]}}"
        ));
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"set_property\",\"contrast\",{c}]}}"
        ));
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"set_property\",\"saturation\",{s}]}}"
        ));
    }

    pub fn seek_to(&self, seconds: f64) {
        let s = seconds.max(0.0);
        let _ = self.send_ipc(&format!(
            "{{\"command\":[\"seek\",{s:.2},\"absolute\"]}}"
        ));
    }

    fn query_f64(&self, prop: &str) -> f64 {
        let Some(resp) = self.send_ipc(&format!("{{\"command\":[\"get_property\",\"{prop}\"]}}")) else {
            return 0.0;
        };
        serde_json::from_str::<Value>(&resp)
            .ok()
            .and_then(|v| v.get("data").and_then(|d| d.as_f64()))
            .filter(|x| x.is_finite())
            .unwrap_or(0.0)
    }

    pub fn get_position(&self) -> (f64, f64, bool) {
        let cur = self.query_f64("time-pos").max(0.0);
        let dur = self.query_f64("duration").max(0.0);
        (cur, dur, self.is_paused)
    }
}

    impl Drop for MpvPlayer {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::config::find_tool;
    use serde_json::Value;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    static SOCK_SEQ: AtomicUsize = AtomicUsize::new(1);

    fn bin_exists(name: &str) -> Option<String> {
        let resolved = find_tool(name);
        if resolved != name && Path::new(&resolved).exists() {
            return Some(resolved);
        }
        if Command::new("sh")
            .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Some(name.to_string());
        }
        None
    }

    pub fn find_mpv() -> Option<String> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            if let Some(p) = bin_exists("mpvpaper") {
                return Some(p);
            }
        }
        bin_exists("mpv")
    }

    fn runtime_sock_path(seq: usize) -> String {
        let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
        format!("{base}/deskpresent_mpv_{}_{}.sock", std::process::id(), seq)
    }

    fn x11_root_wid() -> Option<String> {
        let out = Command::new("xwininfo").arg("-root").output().ok()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        for line in txt.lines() {
            if let Some(idx) = line.find("Window id:") {
                let rest = line[idx + 10..].trim();
                if let Some(id) = rest.split_whitespace().next() {
                    if id.starts_with("0x") {
                        return Some(id.to_string());
                    }
                }
            }
        }
        None
    }

    pub struct MpvPlayer {
        monitor_name: String,
        sock_path: String,
        child: Option<Child>,
        is_paused: bool,
    }

    impl MpvPlayer {
        pub fn new(monitor_name: String) -> Self {
            let seq = SOCK_SEQ.fetch_add(1, Ordering::Relaxed);
            Self {
                monitor_name,
                sock_path: runtime_sock_path(seq),
                child: None,
                is_paused: false,
            }
        }

        fn send_ipc(&self, json_line: &str) -> Option<String> {
            let mut stream = UnixStream::connect(&self.sock_path).ok()?;
            let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
            let msg = format!("{json_line}\n");
            stream.write_all(msg.as_bytes()).ok()?;
            let _ = stream.flush();
            let mut reader = BufReader::new(stream);
            let mut resp = String::new();
            let _ = reader.read_line(&mut resp);
            Some(resp)
        }

        pub fn start(
            &mut self,
            video_path: &str,
            speed: f32,
            muted: bool,
            volume: f32,
            brightness: f32,
            contrast: f32,
            saturation: f32,
        ) -> bool {
            self.start_internal(
                video_path,
                speed,
                muted,
                volume,
                brightness,
                contrast,
                saturation,
                None,
            )
        }

        pub fn start_shader(&mut self, blank_video: &str, shader_glsl: &str) -> bool {
            self.start_internal(blank_video, 1.0, true, 0.0, 0.0, 1.0, 1.0, Some(shader_glsl))
        }

        fn start_internal(
            &mut self,
            video_path: &str,
            speed: f32,
            muted: bool,
            volume: f32,
            brightness: f32,
            contrast: f32,
            saturation: f32,
            glsl_shader: Option<&str>,
        ) -> bool {
            let is_http = video_path.starts_with("http://") || video_path.starts_with("https://");
            if !is_http && !Path::new(video_path).exists() {
                return false;
            }

            // Reuse running mpvpaper / mpv instance via Unix socket IPC when no shader swap is needed
            if glsl_shader.is_none() {
                if let Some(ref mut ch) = self.child {
                    if matches!(ch.try_wait(), Ok(None)) {
                        let escaped = serde_json::to_string(video_path)
                            .unwrap_or_else(|_| format!("\"{video_path}\""));
                        if self
                            .send_ipc(&format!("{{\"command\":[\"loadfile\",{escaped},\"replace\"]}}"))
                            .is_some()
                        {
                            self.set_playback_speed(speed);
                            self.set_audio(muted, volume);
                            self.set_color_grade(brightness, contrast, saturation);
                            self.set_paused(false);
                            return true;
                        }
                    }
                }
            }

            self.stop();
            let _ = std::fs::remove_file(PathBuf::from(&self.sock_path));

            let b_mpv = (brightness.clamp(-0.5, 0.5) * 100.0).round() as i32;
            let c_mpv = ((contrast.clamp(0.5, 2.0) - 1.0) * 100.0).round() as i32;
            let s_mpv = ((saturation.clamp(0.0, 2.0) - 1.0) * 100.0).round() as i32;
            let vol_mpv = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;

            let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
            if is_wayland {
                if let Some(mpvpaper_bin) = bin_exists("mpvpaper") {
                    let mut opts = vec![
                        "config=no".to_string(),
                        "load-scripts=no".to_string(),
                        "osc=no".to_string(),
                        "osd-level=0".to_string(),
                        "vo=gpu-next".to_string(),
                        "hwdec=auto-safe".to_string(),
                        "loop-file=inf".to_string(),
                        "loop-playlist=inf".to_string(),
                        "panscan=1.0".to_string(),
                        "keep-open=yes".to_string(),
                        format!("input-ipc-server={}", self.sock_path),
                        format!("speed={:.2}", speed.clamp(0.25, 2.0)),
                        format!("brightness={b_mpv}"),
                        format!("contrast={c_mpv}"),
                        format!("saturation={s_mpv}"),
                        format!("mute={}", if muted { "yes" } else { "no" }),
                        format!("volume={vol_mpv}"),
                    ];
                    if is_http {
                        opts.push("ytdl=no".to_string());
                    }
                    if let Some(glsl) = glsl_shader {
                        opts.push(format!("glsl-shaders=\"{glsl}\""));
                    }
                    let opts_str = opts.join(" ");
                    let target = if self.monitor_name.is_empty() {
                        "ALL"
                    } else {
                        self.monitor_name.as_str()
                    };
                    // Clear static swaybg layer so mpvpaper is visible on Hyprland/Sway/Omarchy.
                    let _ = Command::new("pkill").args(["-x", "swaybg"]).status();
                    if let Ok(ch) = Command::new(&mpvpaper_bin)
                        .args(["-p", "-a", "FULL", "-o", &opts_str, target, video_path])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        self.child = Some(ch);
                        self.is_paused = false;
                        return true;
                    }
                }
            }

            let Some(mpv_bin) = bin_exists("mpv") else {
                return false;
            };
            let mut args = vec![
                "--no-config".to_string(),
                "--vo=gpu-next".to_string(),
                "--hwdec=auto-safe".to_string(),
                "--no-osc".to_string(),
                "--no-osd-bar".to_string(),
                "--no-input-default-bindings".to_string(),
                "--loop-file=inf".to_string(),
                "--panscan=1.0".to_string(),
                "--keep-open=yes".to_string(),
                "--idle=yes".to_string(),
                format!("--input-ipc-server={}", self.sock_path),
                format!("--speed={:.2}", speed.clamp(0.25, 2.0)),
                format!("--brightness={b_mpv}"),
                format!("--contrast={c_mpv}"),
                format!("--saturation={s_mpv}"),
                format!("--mute={}", if muted { "yes" } else { "no" }),
                format!("--volume={vol_mpv}"),
            ];
            if !is_wayland {
                if let Some(wid) = x11_root_wid() {
                    args.push(format!("--wid={wid}"));
                } else {
                    args.push("--no-border".to_string());
                    args.push("--fullscreen".to_string());
                }
            }
            if is_http {
                args.push("--ytdl=no".to_string());
            }
            if let Some(glsl) = glsl_shader {
                args.push(format!("--glsl-shaders={glsl}"));
            }
            args.push(video_path.to_string());

            match Command::new(&mpv_bin)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(ch) => {
                    self.child = Some(ch);
                    self.is_paused = false;
                    true
                }
                Err(_) => false,
            }
        }

        pub fn stop(&mut self) {
            if let Some(mut ch) = self.child.take() {
                let _ = self.send_ipc("{\"command\":[\"quit\"]}");
                let _ = ch.kill();
                let _ = ch.wait();
            }
            let _ = std::fs::remove_file(PathBuf::from(&self.sock_path));
        }

        pub fn set_paused(&mut self, paused: bool) {
            self.is_paused = paused;
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"set_property\",\"pause\",{paused}]}}"
            ));
        }

        pub fn toggle_pause(&mut self) {
            let next = !self.is_paused;
            self.set_paused(next);
        }

        pub fn set_playback_speed(&mut self, speed: f32) {
            let s = speed.clamp(0.25, 2.0);
            let _ = self.send_ipc(&format!("{{\"command\":[\"set_property\",\"speed\",{s:.2}]}}"));
        }

        pub fn set_audio(&mut self, muted: bool, volume: f32) {
            let v = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"set_property\",\"mute\",{muted}]}}"
            ));
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"set_property\",\"volume\",{v}]}}"
            ));
        }

        pub fn set_color_grade(&self, brightness: f32, contrast: f32, saturation: f32) {
            let b = (brightness.clamp(-0.5, 0.5) * 100.0).round() as i32;
            let c = ((contrast.clamp(0.5, 2.0) - 1.0) * 100.0).round() as i32;
            let s = ((saturation.clamp(0.0, 2.0) - 1.0) * 100.0).round() as i32;
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"set_property\",\"brightness\",{b}]}}"
            ));
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"set_property\",\"contrast\",{c}]}}"
            ));
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"set_property\",\"saturation\",{s}]}}"
            ));
        }

        pub fn seek_to(&self, seconds: f64) {
            let s = seconds.max(0.0);
            let _ = self.send_ipc(&format!(
                "{{\"command\":[\"seek\",{s:.2},\"absolute\"]}}"
            ));
        }

        fn query_f64(&self, prop: &str) -> f64 {
            let Some(resp) = self.send_ipc(&format!("{{\"command\":[\"get_property\",\"{prop}\"]}}"))
            else {
                return 0.0;
            };
            serde_json::from_str::<Value>(&resp)
                .ok()
                .and_then(|v| v.get("data").and_then(|d| d.as_f64()))
                .filter(|x| x.is_finite())
                .unwrap_or(0.0)
        }

        pub fn get_position(&self) -> (f64, f64, bool) {
            let cur = self.query_f64("time-pos").max(0.0);
            let dur = self.query_f64("duration").max(0.0);
            (cur, dur, self.is_paused)
        }
    }

    impl Drop for MpvPlayer {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

pub use imp::{find_mpv, MpvPlayer};
