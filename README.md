# LiveWall — Native Windows 11 Live Wallpaper

An ultra-lightweight, native Windows 11 live video and shader wallpaper app written in **Rust**, powered by **Windows Media Foundation** and **Direct3D 11 / DirectComposition** — no `mpv`, Electron, or WebView2 required.

## Features

- **Windows 11 24H2/25H2/26H2+ Desktop Layering:** Attaches cleanly to the updated `Progman` / `WorkerW` hierarchy with automatic fallback for older Windows 10/11 builds.
- **Native Hardware Video Engine:** Uses `IMFMediaEngine` (Windows Media Foundation) for low-CPU, iGPU-friendly looping playback of `.mp4`, `.mkv`, `.webm`, `.mov`, and `.gif` files.
- **Built-in Interactive HLSL Shaders:** 9 real-time Direct3D 11 shaders rendered via DirectComposition with an option to toggle mouse interaction on/off.
- **Explore & Curated Store:** Browse and download wallpapers directly inside the app with a source selector (`My Repo`, `MotionBGs`, `WallpaperWaves`, `LivelyApp`), live search, pagination, and real-time download progress.
- **Smart Auto-Pause:** Automatically pauses playback when fullscreen/maximized apps are active, on battery/Power Saver, or when the session is locked.
- **Smart 1080p Optimization:** Prompts before compressing oversized (>1080p) videos using FFmpeg (low-priority background encoding) and caches them in `%AppData%\LiveWall\cache\`.
- **In-App Updater & 1-Click Installer:** Built-in GitHub Releases update checker and Inno Setup installer that seamlessly upgrades existing installations.

## Installation

1. Download **`LiveWall-Setup.exe`** (1-Click Installer) or **`LiveWall-Windows11.zip`** (Portable) from the [Releases](https://github.com/Not-RK/livewall-win11/releases) page.
2. Run `LiveWall-Setup.exe` — it installs cleanly to `%LocalAppData%\LiveWall\` and automatically replaces any previous version.

## Building from Source

Requirements: Windows 10/11, Rust toolchain (`stable-x86_64-pc-windows-msvc`).

```powershell
cargo build --release
```

The compiled binary is output to `target\release\livewall.exe`.

## Credits & References

Thanks to these open-source GitHub projects for wallpaper assets, architecture ideas, and UI inspiration:

- [usman-369/wallpapers](https://github.com/usman-369/wallpapers) — Curated live wallpaper collection used in the built-in store
- [aamir-dev7/M7Wall](https://github.com/aamir-dev7/M7Wall) — Inspiration for Rust-native Windows desktop wallpaper & shader concepts
- [lively-community/lively](https://github.com/lively-community/lively) — Inspiration for wallpaper library management and desktop integration ideas
- [MrRockySL/Muro](https://github.com/MrRockySL/Muro) — Modern wallpaper app UI layout inspiration
- [antwny/aura](https://github.com/antwny/aura) — Visual styling and dark/light theme inspiration
