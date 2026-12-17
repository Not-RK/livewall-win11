# LiveWall (Windows 11) — Feature Roadmap & TODO

## Phase 1: Instant UX & Stability (Done)
- [x] **Instant-Apply + Background Optimizer:** Play selected video immediately (0s wait), then build the 1080p iGPU proxy in a background thread at low CPU priority (`BELOW_NORMAL_PRIORITY_CLASS`) and hot-swap once ready.
- [x] **Safe-Swap Decode Guard:** Verify a new video/proxy decodes cleanly before replacing the active wallpaper (prevents black screens on corrupted files).
- [x] **Clear Cache Option:** Added `Clear 1080p Cache` in the tray menu.

## Phase 2: Original Windows 11-Native Features (Inspired, Not Cloned)
- [x] **Mica Quick-Panel (Instead of a heavy Studio app):** A compact Windows 11 Mica flyout with recent wallpapers (up to 5), 1-click apply, Play/Pause, Cache Clear, and Smart Auto-Pause toggles.
- [x] **Gaming & Battery Intelligence (LiveWall Exclusive):** Smart pause on fullscreen games, maximized apps, and battery/Power Saver.
- [ ] **Per-Monitor & Span Modes:** Support independent wallpapers per display or spanning across monitors.
- [ ] **Optional Reactive Backdrop Mode:** Lightweight mouse-reactive / audio-reactive desktop effects.
