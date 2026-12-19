# DeskPresent — Cross-Platform Live Video Wallpaper

A lightweight live video, stream, and shader wallpaper application written in **Rust** (`eframe`/`egui`), supporting **Windows 11** and **Linux (Wayland & X11)**.

## Features

- **0ms Gapless Looping (`mpv` Engine):** Uses `mpv` over JSON IPC (`d3d11va` + `gpu-next` on Windows, `mpvpaper` on Wayland / `mpv` on X11) with automatic Windows Media Foundation fallback.
- **Instant Live Color Grading:** Real-time **Brightness**, **Contrast**, and **Saturation** adjustments via `mpv` IPC (with FFmpeg re-encode fallback).
- **Web & YouTube Streaming + Mini Media Player:** Stream videos directly from `yt-dlp`-supported sites with optional audio, playback speed, seek bar, or auto-trim local loops.
- **Multi-Source Discover Store:** Browse wallpapers across `My Repo`, `MotionBGs`, `WallpaperWaves`, and `LivelyApp` with live search, pagination, quality selection (`HD` / `1080p` / `4K`), and progress tracking.
- **Smart Auto-Pause & 1080p Cache:** Automatically pauses on fullscreen apps or battery power, and optionally downscales oversized videos in background FFmpeg (`-threads 2`, low priority).
- **Built-in D3D11 Shaders (Windows):** Real-time HLSL shaders via DirectComposition with an option to toggle mouse interactivity.
- **Dux Modular Shell Plugin (`dms-stream-wallpaper/`):** Companion QML composite plugin for `dms` (`Hyprland` / `Quickshell`) with hybrid GPU isolation and live IPC.

## Installation

### Windows 11
1. Download **`DeskPresent-Setup.exe`** (1-Click Installer) or **`DeskPresent-Windows11.zip`** (Portable) from [Releases](https://github.com/Not-RK/livewall-win11/releases).
2. Run `DeskPresent-Setup.exe` — installs to `%LocalAppData%\DeskPresent\` and supports one-click in-app updates.
3. *(Recommended)* Install `mpv` for 0ms looping and live Color Grading (falls back automatically to Media Foundation if absent).

### Linux (`x86_64` — Wayland & X11)
1. Install runtime tools:
   - **Wayland (`Hyprland` / `Sway` / `Omarchy`):** `mpvpaper`, `mpv`, `ffmpeg`, `yt-dlp`
   - **X11 (`XFCE` / `Cinnamon` / `i3` / `KDE X11`):** `mpv`, `ffmpeg`, `yt-dlp`
2. Download **`DeskPresent-Linux-x86_64.tar.gz`** from [Releases](https://github.com/Not-RK/livewall-win11/releases), extract it, and run `./DeskPresent`.

## Building from Source

```bash
cargo build --release
```

- **Windows output:** `target\release\DeskPresent.exe`
- **Linux output:** `target/release/DeskPresent` (requires GTK3, XCB, XKB, and OpenSSL dev headers)

## Credits & References

Thanks to these open-source GitHub projects for wallpaper assets, architecture ideas, and UI inspiration:

- [lively-community/lively](https://github.com/lively-community/lively) — Wallpaper library management and seamless looping concepts
- [usman-369/wallpapers](https://github.com/usman-369/wallpapers) — Curated animated wallpaper collection
- [MrRockySL/Muro](https://github.com/MrRockySL/Muro) — Modern wallpaper app UI layout inspiration
- [antwny/aura](https://github.com/antwny/aura) — Visual styling and dark/light theme inspiration
