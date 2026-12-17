# LiveWall (Windows 11)

Ultra-lightweight, native-feeling Windows 11 live video wallpaper written in **Rust**, powered by **mpv** and **FFmpeg**.

## Features
- **Windows 11 24H2/25H2/26H2+ Compatible:** Uses the updated `Progman` / `WorkerW` hierarchy with fallback for older builds.
- **iGPU Optimized:** Uses `mpv` with `vo=gpu`, `gpu-context=d3d11`, `hwdec=d3d11va`, and `--panscan=1.0` (no black bars).
- **PerMonitorV2 DPI Aware:** Crisp rendering on 125% / 150% scaled displays.
- **Smart Auto-Pause:** Pauses automatically on fullscreen/maximized apps and battery/Power Saver.
- **Smart 1080p Caching:** Automatically downscales >1080p videos to 1080p H.264 in `%AppData%\LiveWall\cache\`.
