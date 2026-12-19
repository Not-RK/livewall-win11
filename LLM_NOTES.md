# LLM & Contributor Architecture Notes

This document summarizes the repository layout, module responsibilities, and technical constraints so any developer or AI assistant can work on **DeskPresent** cleanly with minimal context overhead.

---

## 1. Hard Build Approval Rule (`AGENTS.md`)

Never trigger local release builds (`cargo build --release`), Inno Setup, GitHub Actions CI (`gh workflow run build.yml`), or releases without **asking the user first** to pick a target:
1. **Windows + Linux** (`target=both`)
2. **Only Linux** (`target=linux`)
3. **Only Windows** (`target=windows`)

CI in `.github/workflows/build.yml` uses `workflow_dispatch` with `inputs.target` specifically so pushes do not trigger unapproved builds.

---

## 2. Repository Map

| Path | Purpose |
| :--- | :--- |
| `AGENTS.md` | Workspace-level build target approval rule. |
| `Cargo.toml` | Binary `DeskPresent`; cross-platform deps (`eframe`, `image`, `ureq`, `rfd`, `serde`) + `[target.'cfg(windows)'.*]` (`windows`, `winres`). |
| `build.rs` | `#[cfg(windows)]` application icon (`assets/icon.ico`) & PerMonitorV2 DPI manifest. |
| `src/main.rs` | `win_app` (Win32 tray + host windows + `WNDPROC` loop) & `linux_app` (`--daemon` Unix socket server + `--ui` dashboard launcher). |
| `src/mpv.rs` | Cross-platform `mpv` controller: Windows named pipe (`d3d11va` + `gpu-next`) & Linux `mpvpaper` (Wayland) / `mpv` (X11) Unix socket IPC, always isolated with `--no-config`. |
| `src/media.rs` | `#[cfg(windows)]` fallback player using Media Foundation (`IMFMediaEngine`) + D3D11 + DirectComposition. |
| `src/shader.rs` | `#[cfg(windows)]` built-in D3D11 HLSL shaders (`D3DCompile` + DirectComposition) with `mouse_interactive` toggle. |
| `src/desktop.rs` | Windows `Progman`/`WorkerW` desktop attachment + Linux `hyprctl monitors -j` / `xrandr` monitor enumeration. |
| `src/autopause.rs` | Fullscreen + battery detection (Win32 `SHQueryUserNotificationState`/`GetSystemPowerStatus` & Linux `/sys/class/power_supply`/Hyprland/X11). |
| `src/ffmpeg.rs` | `ffprobe` inspection, low-priority 1080p H.264 caching, `.gif` conversion, thumbnail generation. |
| `src/youtube.rs` | `yt-dlp` metadata, auto-trim loop import, and direct live stream URL resolution. |
| `src/online.rs` | Embedded `store/store.json`, jsDelivr CDN refresh, scrapers (`MotionBGs`, `WallpaperWaves`, `LivelyApp`), quality extraction, streaming download with progress/cancel. |
| `src/ui.rs` | Shared `eframe`/`egui` GUI (`DeskPresentApp`) using `PostMessageW` (Windows) or Unix socket IPC (Linux) via `notify_daemon()`. |
| `src/config.rs` | Persistent `config.json` (`%APPDATA%\DeskPresent` / `~/.config/deskpresent`), tool discovery, Windows Registry / XDG `.desktop` startup toggle. |
| `src/updater.rs` | GitHub Releases checker (`DeskPresent-Setup.exe` on Windows, `DeskPresent-Linux-x86_64.tar.gz` on Linux). |
| `dms-stream-wallpaper/` | Companion Dux Modular Shell (`dms`) composite QML plugin (`StreamDaemon.qml`, `StreamWidget.qml`, `StreamSettings.qml`, `StartupCheck.qml`). |
| `store/store.json` & `assets/wallpapers/` | Curated store metadata & `.mp4` assets served via jsDelivr CDN (`Not-RK/livewall-win11@main`). |
| `installer/deskpresent.iss` | Inno Setup script for Windows 11 1-Click Installer (`%LocalAppData%\DeskPresent`). |
| `.github/workflows/build.yml` | Manual `workflow_dispatch` CI workflow supporting `both`, `linux`, or `windows` builds. |

---

## 3. Key Technical Decisions & Gotchas

- **Always Isolate `mpv`:** Pass `--no-config` (`config=no load-scripts=no` in `mpvpaper`) so user `mpv.conf` upscaler shaders or Lua scripts never load on wallpapers.
- **No Unthrottled FFmpeg:** Always run background encodes with `-threads 2` and `IDLE_PRIORITY_CLASS` on Windows.
- **Shared GUI (`src/ui.rs`):** Keep UI platform-agnostic; OS communication goes through `notify_daemon()` and `open_dir_in_file_manager()`.
- **Dux Plugin (`dms-stream-wallpaper/`):** Uses verified `dms v2.2-beta` QML imports (`qs.DCommon.Widgets`, `qs.Modules.Plugins`, `Theme.*`), defaults to Intel iGPU (`LIBVA_DRIVER_NAME=iHD`) to avoid waking hybrid dGPUs, and uses `[m]pvpaper` in `pkill -f` so cleanup never self-terminates.
