import QtQuick
import qs.Common
import qs.Modules.Plugins

PluginSettings {
    id: root
    pluginId: "streamWallpaper"

    ToggleSetting {
        settingKey: "serviceEnabled"
        label: "Enable Live Wallpaper Service"
        description: "Master ON/OFF switch for streamWallpaper (stops mpvpaper cleanly when OFF)"
        defaultValue: true
    }

    StringSetting {
        settingKey: "targetScreen"
        label: "Target Monitor"
        description: "Wayland output name (e.g. eDP-1) or ALL for all monitors"
        placeholder: "eDP-1"
        defaultValue: "eDP-1"
    }

    SelectionSetting {
        settingKey: "gpuMode"
        label: "GPU Decode Mode"
        description: "Keep on Intel iGPU to prevent waking the RTX 5050 dGPU on battery"
        options: [
            { label: "Intel iGPU (Recommended · Low Power)", value: "intel" },
            { label: "Auto (auto-safe)", value: "auto" },
            { label: "NVIDIA dGPU (RTX 5050)", value: "nvidia" }
        ]
        defaultValue: "intel"
    }

    SelectionSetting {
        settingKey: "maxHeight"
        label: "Max Stream Resolution"
        description: "Caps yt-dlp format height to keep video decode lightweight"
        options: [
            { label: "720p", value: 720 },
            { label: "1080p (Recommended)", value: 1080 },
            { label: "1440p", value: 1440 },
            { label: "4K (2160p)", value: 2160 }
        ]
        defaultValue: 1080
    }

    ToggleSetting {
        settingKey: "muted"
        label: "Start Muted"
        description: "Uses no-audio inside mpvpaper when enabled (saves CPU & power)"
        defaultValue: true
    }

    SliderSetting {
        settingKey: "volume"
        label: "Stream Volume"
        description: "Default playback volume when unmuted"
        defaultValue: 50
        minimum: 0
        maximum: 100
        unit: "%"
    }

    ToggleSetting {
        settingKey: "pauseOnBattery"
        label: "Pause on Battery"
        description: "Automatically pauses stream playback when unplugged"
        defaultValue: true
    }

    ToggleSetting {
        settingKey: "stopOnBattery"
        label: "Stop on Battery"
        description: "Fully terminates mpvpaper when running on battery power"
        defaultValue: false
    }

    ToggleSetting {
        settingKey: "cacheLocally"
        label: "Cache Loop Locally"
        description: "Download stream to ~/.cache/dms-stream-wallpaper and hand off to DMS native video wallpaper"
        defaultValue: false
    }

    ToggleSetting {
        settingKey: "autoMatugen"
        label: "Sync Dynamic Colors (matugen)"
        description: "Extract one frame with ffmpeg and update DMS colors via dms matugen queue"
        defaultValue: false
    }

    ToggleSetting {
        settingKey: "syncLockFrame"
        label: "Sync Lockscreen Frame"
        description: "Exports 1 video frame and temporarily sets it while locked so DMS/hyprlock matches the live wallpaper"
        defaultValue: true
    }

    ToggleSetting {
        settingKey: "useDeskpresentDaemon"
        label: "Sync with DeskPresent Daemon"
        description: "Also forward Live ON/OFF state to DeskPresent Linux daemon socket if installed"
        defaultValue: false
    }

    ToggleSetting {
        settingKey: "resumeOnStartup"
        label: "Resume Last Stream on Startup"
        description: "Automatically replay the last stream URL when DMS loads the plugin"
        defaultValue: false
    }
}
