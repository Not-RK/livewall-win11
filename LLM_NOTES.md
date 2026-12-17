# LLM & Contributor Architecture Notes

This document summarizes the repository structure, module responsibilities, and key technical decisions/gotchas so any developer or AI assistant can navigate and modify the codebase with minimal token/time overhead.

---

## 1. Repository Map

| Path | Purpose |
| :--- | :--- |
| `Cargo.toml` | Rust dependencies (`eframe 0.29`, `windows 0.58`, `ureq`, `serde`, `image` with `jpeg`/`png`/`webp`, `tray-icon`, `rfd`). |
| `build.rs` | Embeds Windows application manifest (PerMonitorV2 DPI awareness) and icon resources. |
| `src/main.rs` | Entry point, single-instance / tray icon setup, `WNDPROC` message loop, wallpaper/shader lifecycle orchestration, IPC/auto-pause timer. |
| `src/desktop.rs` | Windows 11 `Progman` / `WorkerW` desktop attachment (`0x052C` spawn message, 24H2/25H2+ child `WorkerW` handling + legacy top-level fallback). |
| `src/media.rs` | Native Windows Media Foundation (`IMFMediaEngine`) + D3D11 + DirectComposition (`IDCompositionVisual`) video renderer. |
| `src/shader.rs` | 9 built-in D3D11 HLSL pixel shaders (`D3DCompile`), DirectComposition swapchain loop, and `mouse_interactive` toggle. |
| `src/autopause.rs` | Polls `SHQueryUserNotificationState`, foreground `IsZoomed` / fullscreen bounds, `GetSystemPowerStatus`, and session lock state. |
| `src/ffmpeg.rs` | `ffprobe` inspection, low-priority 1080p H.264 caching (`%AppData%\LiveWall\cache\`), thumbnail extraction, `.gif`/`.mov` conversion. |
| `src/online.rs` | Embedded store loader (`store/store.json`), jsDelivr CDN refresh, scrapers (`MotionBGs`, `WallpaperWaves`, `LivelyApp`), streaming download with progress/cancel. |
| `src/ui.rs` | `eframe` / `egui` GUI (`LiveWallApp`): sidebar navigation (`Library`, `Explore`, `Shaders`, `Settings`), 3-column grids, source pills, modals, bottom playback bar. |
| `src/config.rs` | Persistent `config.json` in `%AppData%\LiveWall\`, library/downloads/cache/thumbs directory helpers, Windows startup registry toggle. |
| `src/updater.rs` | Checks GitHub Releases API for newer versions and downloads/launches the `LiveWall-Setup.exe` installer. |
| `store/store.json` | Metadata index (59 curated wallpapers) embedded at compile time and also fetched from jsDelivr CDN. |
| `store/thumbs/` | Pre-generated `.jpg` thumbnails for the curated store. |
| `assets/wallpapers/` | Curated `.mp4` wallpaper files served via jsDelivr CDN (`cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/assets/wallpapers/...`). |
| `installer/livewall.iss` | Inno Setup script for 1-click install/upgrade to `%LocalAppData%\LiveWall\`. |
| `.github/workflows/build.yml` | CI workflow (`windows-latest`) building release binary, portable `.zip`, and Inno Setup `.exe`. |

---

## 2. Key Technical Decisions & Gotchas

### A. Windows 11 24H2/25H2+ Desktop Layering (`src/desktop.rs`)
- Modern Windows 11 builds place `WorkerW` as a **child** of `Progman` (behind `SHELLDLL_DefView`) rather than a top-level sibling window.
- Always send `0x052C` (`WM_SPAWN_WORKER`) to `Progman`, then check `FindWindowExW(progman, ..., "WorkerW", ...)` first before falling back to enumerating top-level `WorkerW` windows.

### B. Zero-Dependency Video Playback (`src/media.rs`)
- Do **not** use `mpv`, Electron, or WebView2.
- Video playback runs natively via `IMFMediaEngine` backed by a D3D11 DXGI device manager and DirectComposition visual attached to the wallpaper host HWND.
- Keep `windows` crate features minimal and explicitly listed in `Cargo.toml` to keep build times fast.

### C. FFmpeg System Responsiveness (`src/ffmpeg.rs`)
- Never run unthrottled FFmpeg on the main thread or at normal priority; it can starve iGPU/CPU systems.
- Always spawn FFmpeg with `BELOW_NORMAL_PRIORITY_CLASS` (`0x00004000`) and `-threads 2`.
- Only prompt for 1080p downscaling when a video exceeds 1080p or the size threshold, and wait for conversion to finish with a progress modal before applying.

### D. Explore Sources, CDN & Pagination (`src/online.rs`, `src/ui.rs`)
- **Curated Store (`My Repo`):**
  - `store/store.json` is embedded via `include_str!("../store/store.json")` so the store opens in `0 ms` even offline.
  - Remote URLs use **jsDelivr CDN** (`cdn.jsdelivr.net/gh/Not-RK/livewall-win11@main/...`) rather than `raw.githubusercontent.com` for better reliability across ISPs.
  - `OnlineWallpaper.mp4_url` requires `#[serde(alias = "video_url")]` to match `store/store.json`.
- **Image Decoding:**
  - `WallpaperWaves` and `LivelyApp` serve `.webp` thumbnails. Keep `"webp"` in `image` crate features in `Cargo.toml`.
- **Pagination Quirks (Show More):**
  - **MotionBGs:** Homepage pagination is `https://motionbgs.com/<page>/` (trailing slash). `/?page=<page>` returns page 1! Search uses `/search?q=<q>&page=<page>`.
  - **WallpaperWaves:** Uses `https://wallpaperwaves.com/page/<page>/`.
  - **LivelyApp:** Uses static category pages (`""`, `anime/`, `cars/`, `space/`, `art-fantasy/`, `games/`, `nature/`, `4k/`) mapped by `page` index.
  - **Blocked/Non-MP4 Sites:** Sites behind strict Cloudflare (`403`) or without direct `.mp4` streams are intentionally excluded.

### E. CI & Releases (`.github/workflows/build.yml`)
- Push commits to `main` to trigger `Build LiveWall (Windows 11)` on `windows-latest`.
- Artifacts produced: `LiveWall-Windows11.zip` and `LiveWall-Setup.exe`.
- Do not attach `assets/wallpapers/` videos to GitHub Releases; keep releases focused on the app binaries/installer.
