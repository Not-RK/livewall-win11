# LiveWall (Windows 11) — Feature Roadmap & TODO

## Phase 1: Instant UX & Stability (Done)
- [x] **Instant-Apply + Background Optimizer:** Play selected video immediately (0s wait), then build the 1080p iGPU proxy in a background thread at low CPU priority (`BELOW_NORMAL_PRIORITY_CLASS`) and hot-swap once ready.
- [x] **Safe-Swap Decode Guard:** Verify a new video/proxy decodes cleanly before replacing the active wallpaper (prevents black screens on corrupted files).
- [x] **Clear Cache Option:** Added `Clear 1080p Cache` in the UI and tray menu.

## Phase 2: Original Windows 11-Native Features (Done)
- [x] **Modern Pure-Rust `egui` Dashboard:** Rounded dark-mode UI with toggle switches, Wallpaper Library cards, and 0 MB UI RAM when closed.
- [x] **Video Thumbnails in Library Cards:** FFmpeg generates cached `.jpg` thumbnails in `%AppData%\LiveWall\thumbs\`.
- [x] **Per-Monitor & Span Modes:** Independent wallpaper per monitor or spanning across all monitors.
- [x] **Gaming & Battery Intelligence (LiveWall Exclusive):** Smart pause on fullscreen games, maximized apps, and battery/Power Saver.
- [x] **Mouse & Audio-Reactive Shaders:** Built-in `Nebula Drift`, `Synthwave Grid`, and `Aurora Pulse` reactive backdrops.
- [x] **1-Click Windows Installer (`LiveWall-Setup.exe`):** Per-user Inno Setup installer built in GitHub Actions.
