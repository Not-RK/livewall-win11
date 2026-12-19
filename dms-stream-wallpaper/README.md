# Stream Wallpaper — Dux Modular Shell (`dms`) Plugin

Native composite plugin (`type: "composite"`) for **Dux Modular Shell (`dms` v2.0+)** to stream live videos, HLS/DASH, and YouTube/Twitch URLs as wallpapers via isolated `mpvpaper`.

## Features
- **Isolated `mpvpaper`:** Passes `config=no load-scripts=no osc=no osd-level=0 ytdl=no loop-playlist=inf` so your `~/.config/mpv/mpv.conf` and Lua scripts (`material-osc`, `thumbfast`, `upscale-menu`) never load on the wallpaper.
- **Hybrid GPU Safety:** Defaults to **Intel iGPU** (`LIBVA_DRIVER_NAME=iHD`, `hwdec=vaapi`, `vulkan-device="Intel(R) Graphics (RPL-S)"`) so your **RTX 5050** stays asleep. Switchable in settings (`intel` / `auto` / `nvidia`).
- **Safe `yt-dlp` Resolution:** Passes URLs strictly as array arguments / positional `"$1"` (never interpolated into shell strings), with resolution cap (`720p`–`4K`).
- **Live IPC Control:** Control playback without respawning `mpvpaper` via `/run/user/<uid>/dms-stream-<screen>.sock` + `socat`.
- **Power Saving:** Uses `mpvpaper -p -a FULL` + binds to `IdleService.isShellLocked`, `IdleService.monitorsOff`, and `BatteryService.isPluggedIn`.
- **DMS Coexistence:** Hides DMS `WallpaperBackground` for the active streaming monitor while playing and restores it on stop/destroy.
- **Optional Modes:** Local cache handoff to DMS native `VideoWallpaperLayer` (`~/.cache/dms-stream-wallpaper/<hash>.mp4`) and single-frame `matugen` color sync.

## Installation
Copy the plugin files into:
```bash
mkdir -p ~/.config/dms/plugins/streamWallpaper
cp plugin.json StartupCheck.qml StreamDaemon.qml StreamWidget.qml StreamSettings.qml README.md ~/.config/dms/plugins/streamWallpaper/
```

## Verification Checklist
1. Reload plugin in running DMS without restarting:
   ```bash
   dms ipc call plugin-scan reload streamWallpaper
   ```
2. Verify IPC handlers registered:
   ```bash
   dms ipc show | grep -A 15 "streamWallpaper"
   ```
3. Play a stream & verify isolated `mpvpaper` flags (and RTX 5050 stays idle):
   ```bash
   dms ipc call streamWallpaper play "https://www.youtube.com/watch?v=jfKfPfyJRdk"
   pgrep -af mpvpaper
   nvidia-smi --query-compute-apps=pid,process_name --format=csv,noheader
   ```
4. Test pause/resume, lock (`dms ipc call lock lock`), fullscreen window (`-a FULL`), and clean teardown:
   ```bash
   dms ipc call streamWallpaper togglePause
   dms ipc call streamWallpaper stop
   dms ipc call plugins disable streamWallpaper
   ```
