import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services

Item {
    id: root

    property string pluginId: "streamWallpaper"
    property var pluginService: null
    property var popoutService: null

    // Persisted settings (loaded from PluginService)
    property string targetScreen: "eDP-1"
    property string gpuMode: "intel"         // "intel" | "auto" | "nvidia"
    property int maxHeight: 1080
    property bool muted: true
    property int volume: 50
    property bool pauseOnBattery: true
    property bool stopOnBattery: false
    property bool cacheLocally: false
    property bool autoMatugen: false
    property bool resumeOnStartup: false
    property string lastUrl: ""

    // Runtime state
    property string statusText: "idle"       // "idle" | "resolving" | "playing" | "paused" | "error"
    property string currentUrl: ""
    property string resolvedUrl: ""
    property string resolvedTitle: ""
    property string errorMessage: ""
    property string activeScreen: ""
    property string cachedPath: ""
    property bool isPaused: false
    property bool userPaused: false
    property bool systemPaused: false
    property bool suspendedForBattery: false
    property var historyList: []
    property var savedWallpaperScreenPrefs: null
    property bool wallpaperPrefsHidden: false
    property int generation: 0
    property int retryCount: 0
    property string resolvedAudioUrl: ""
    property string runtimeDir: "/tmp"

    function sockPath(screen) {
        const safeScreen = (screen && screen.length > 0 ? screen : "default").replace(/[^a-zA-Z0-9_-]/g, "_");
        return runtimeDir + "/dms-stream-" + safeScreen + ".sock";
    }

    function publishState() {
        PluginService.setGlobalVar(pluginId, "status", statusText);
        PluginService.setGlobalVar(pluginId, "currentUrl", currentUrl);
        PluginService.setGlobalVar(pluginId, "resolvedTitle", resolvedTitle);
        PluginService.setGlobalVar(pluginId, "activeScreen", activeScreen);
        PluginService.setGlobalVar(pluginId, "isPaused", isPaused);
        PluginService.setGlobalVar(pluginId, "muted", muted);
        PluginService.setGlobalVar(pluginId, "volume", volume);
        PluginService.setGlobalVar(pluginId, "errorMessage", errorMessage);
        PluginService.setGlobalVar(pluginId, "cachedPath", cachedPath);
        PluginService.setGlobalVar(pluginId, "gpuMode", gpuMode);
        PluginService.setGlobalVar(pluginId, "targetScreen", targetScreen);
        PluginService.setGlobalVar(pluginId, "history", historyList);
    }

    function loadSettings() {
        if (!pluginService) return;
        targetScreen = pluginService.loadPluginData(pluginId, "targetScreen", "eDP-1") || "eDP-1";
        gpuMode = pluginService.loadPluginData(pluginId, "gpuMode", "intel") || "intel";
        maxHeight = Number(pluginService.loadPluginData(pluginId, "maxHeight", 1080)) || 1080;
        muted = Boolean(pluginService.loadPluginData(pluginId, "muted", true));
        volume = Math.max(0, Math.min(100, Number(pluginService.loadPluginData(pluginId, "volume", 50))));
        pauseOnBattery = Boolean(pluginService.loadPluginData(pluginId, "pauseOnBattery", true));
        stopOnBattery = Boolean(pluginService.loadPluginData(pluginId, "stopOnBattery", false));
        cacheLocally = Boolean(pluginService.loadPluginData(pluginId, "cacheLocally", false));
        autoMatugen = Boolean(pluginService.loadPluginData(pluginId, "autoMatugen", false));
        resumeOnStartup = Boolean(pluginService.loadPluginData(pluginId, "resumeOnStartup", false));
        lastUrl = pluginService.loadPluginData(pluginId, "lastUrl", "") || "";

        const savedHist = pluginService.loadPluginState(pluginId, "history", []);
        if (Array.isArray(savedHist)) {
            historyList = savedHist;
        }
        publishState();
    }

    function pushHistory(url, title) {
        const cleanUrl = (url || "").trim();
        if (!cleanUrl) return;
        const entry = {
            url: cleanUrl,
            title: (title && title.length > 0 ? title : cleanUrl),
            ts: Date.now()
        };
        const next = [entry];
        for (let i = 0; i < historyList.length && next.length < 15; i++) {
            const item = historyList[i];
            if (item && item.url && item.url !== cleanUrl) {
                next.push(item);
            }
        }
        historyList = next;
        if (pluginService) {
            pluginService.savePluginState(pluginId, "history", historyList);
        }
        publishState();
    }

    function isDirectMediaUrl(url) {
        const lower = (url || "").toLowerCase().split("?")[0];
        return lower.endsWith(".mp4") || lower.endsWith(".webm") || lower.endsWith(".mkv") ||
               lower.endsWith(".mov") || lower.endsWith(".m4v") || lower.endsWith(".m3u8") ||
               lower.endsWith(".mpd") || lower.endsWith(".gif");
    }

    function isOnBattery() {
        return BatteryService.batteryAvailable && !BatteryService.isPluggedIn;
    }

    function hideDmsWallpaperForScreen(screenName) {
        try {
            if (!SettingsData || typeof SettingsData.screenPreferences === "undefined") return;
            const currentPrefs = SettingsData.screenPreferences || {};
            const wpPrefs = currentPrefs["wallpaper"];
            if (!wallpaperPrefsHidden) {
                savedWallpaperScreenPrefs = wpPrefs ? wpPrefs.slice() : null;
            }
            if (screenName === "ALL") {
                const copy = Object.assign({}, currentPrefs);
                copy["wallpaper"] = [];
                SettingsData.screenPreferences = copy;
                wallpaperPrefsHidden = true;
            } else if (Array.isArray(wpPrefs)) {
                const filtered = wpPrefs.filter(function(s) { return s !== screenName; });
                const copy = Object.assign({}, currentPrefs);
                copy["wallpaper"] = filtered;
                SettingsData.screenPreferences = copy;
                wallpaperPrefsHidden = true;
            }
        } catch (e) {
            // Keep running even if SettingsData shape differs across DMS builds.
        }
    }

    function restoreDmsWallpaperPrefs() {
        if (!wallpaperPrefsHidden) return;
        try {
            if (SettingsData && typeof SettingsData.screenPreferences !== "undefined") {
                const copy = Object.assign({}, SettingsData.screenPreferences || {});
                if (savedWallpaperScreenPrefs === null) {
                    delete copy["wallpaper"];
                } else {
                    copy["wallpaper"] = savedWallpaperScreenPrefs;
                }
                SettingsData.screenPreferences = copy;
            }
        } catch (e) {
            // Ignore restore errors during teardown.
        }
        wallpaperPrefsHidden = false;
        savedWallpaperScreenPrefs = null;
    }

    function buildMpvOptions(screenName, audioUrl) {
        const parts = [
            "config=no",
            "load-scripts=no",
            "osc=no",
            "osd-level=0",
            "ytdl=no",
            "loop-playlist=inf",
            "loop-file=inf",
            "panscan=1.0",
            "keep-open=yes",
            "input-ipc-server=" + sockPath(screenName)
        ];

        if (muted) {
            parts.push("no-audio");
            parts.push("mute=yes");
        } else {
            parts.push("mute=no");
            parts.push("volume=" + volume);
            if (audioUrl && audioUrl.length > 0) {
                parts.push("audio-file=\"" + audioUrl.replace(/"/g, "") + "\"");
            }
        }

        // Hybrid GPU isolation: default Intel iGPU keeps RTX 5050 asleep.
        if (gpuMode === "intel") {
            parts.push("hwdec=vaapi");
            parts.push("vo=gpu-next");
            parts.push("gpu-api=vulkan");
            parts.push("vulkan-device=\"Intel(R) Graphics (RPL-S)\"");
        } else if (gpuMode === "nvidia") {
            parts.push("hwdec=nvdec");
            parts.push("vo=gpu-next");
            parts.push("gpu-api=vulkan");
            parts.push("vulkan-device=\"NVIDIA GeForce RTX 5050 Laptop GPU\"");
        } else {
            parts.push("hwdec=auto-safe");
            parts.push("vo=gpu-next");
            parts.push("gpu-api=auto");
        }

        return parts.join(" ");
    }

    function sendIpc(jsonCmd) {
        const screen = activeScreen || targetScreen || "eDP-1";
        const sock = sockPath(screen);
        Proc.runCommand("streamWallpaper-ipc", [
            "sh", "-c",
            "printf '%s\\n' \"$1\" | socat - UNIX-CONNECT:\"$2\" >/dev/null 2>&1 || true",
            "_",
            jsonCmd,
            sock
        ], function() {}, 0);
    }

    function killStaleMpvpaper(cb) {
        // Bracket trick [m] prevents pkill -f from matching its own sh -c command line.
        const script =
            "pkill -f '[m]pvpaper.*dms-stream-.*\\.sock' >/dev/null 2>&1 || true; " +
            "rm -f \"$1\"/dms-stream-*.sock >/dev/null 2>&1 || true";
        Proc.runCommand("streamWallpaper-cleanup", ["sh", "-c", script, "_", runtimeDir], function() {
            if (cb) cb();
        }, 0);
    }

    function syncPlaybackPauseState() {
        const shouldSystemPause =
            IdleService.isShellLocked ||
            IdleService.monitorsOff ||
            (pauseOnBattery && isOnBattery());

        systemPaused = shouldSystemPause;

        if (stopOnBattery && isOnBattery() && (statusText === "playing" || statusText === "paused")) {
            suspendedForBattery = true;
            stopStream(false);
            return;
        }

        if (suspendedForBattery && !isOnBattery() && lastUrl.length > 0 && resumeOnStartup) {
            suspendedForBattery = false;
            playUrl(lastUrl);
            return;
        }

        if (statusText !== "playing" && statusText !== "paused") return;

        const targetPaused = userPaused || systemPaused;
        isPaused = targetPaused;
        statusText = targetPaused ? "paused" : "playing";
        sendIpc(JSON.stringify({ command: ["set_property", "pause", targetPaused] }));
        publishState();
    }

    function triggerMatugen(mediaUrl) {
        if (!autoMatugen || !mediaUrl) return;
        const script =
            "dir=\"$HOME/.cache/dms-stream-wallpaper\"; " +
            "mkdir -p \"$dir\"; " +
            "frame=\"$dir/matugen_frame.jpg\"; " +
            "ffmpeg -y -loglevel error -ss 1 -i \"$1\" -frames:v 1 \"$frame\" && " +
            "dms matugen queue --kind image --value \"$frame\" >/dev/null 2>&1 || true";
        Proc.runCommand("streamWallpaper-matugen", ["sh", "-c", script, "_", mediaUrl], function() {}, 0);
    }

    function launchMpvpaper(mediaUrl, audioUrl, myGen) {
        if (myGen !== generation) return;
        const screen = targetScreen || "eDP-1";
        activeScreen = screen;
        resolvedUrl = mediaUrl;
        resolvedAudioUrl = audioUrl || "";

        const mpvOpts = buildMpvOptions(screen, resolvedAudioUrl);
        const envArgs = [];
        if (gpuMode === "intel") {
            envArgs.push("LIBVA_DRIVER_NAME=iHD");
        } else if (gpuMode === "nvidia") {
            envArgs.push("LIBVA_DRIVER_NAME=nvidia");
        }

        killStaleMpvpaper(function() {
            if (myGen !== generation) return;

            hideDmsWallpaperForScreen(screen);

            const baseArgs = [
                "mpvpaper",
                "-p",
                "-a", "FULL",
                "-o", mpvOpts,
                screen,
                mediaUrl
            ];
            const cmd = envArgs.length > 0 ? ["env"].concat(envArgs).concat(baseArgs) : baseArgs;

            mpvProcess.command = cmd;
            mpvProcess.running = true;

            userPaused = false;
            isPaused = systemPaused;
            statusText = isPaused ? "paused" : "playing";
            errorMessage = "";
            publishState();

            if (autoMatugen) {
                triggerMatugen(mediaUrl);
            }
            if (isPaused) {
                pauseSyncTimer.restart();
            }
        });
    }

    function cacheLoopAndApply(url, myGen) {
        statusText = "resolving";
        errorMessage = "";
        publishState();

        const fmt = muted
            ? ("bestvideo[height<=" + maxHeight + "][ext=mp4]/best[height<=" + maxHeight + "]/best")
            : ("bestvideo[height<=" + maxHeight + "]+bestaudio/best[height<=" + maxHeight + "]/best");

        const script =
            "set -e; " +
            "dir=\"$HOME/.cache/dms-stream-wallpaper\"; " +
            "mkdir -p \"$dir\"; " +
            "hash=$(printf '%s' \"$1\" | sha256sum | cut -c1-16); " +
            "out=\"$dir/${hash}.mp4\"; " +
            "if [ ! -s \"$out\" ]; then " +
            "  yt-dlp --no-playlist -f \"$2\" --merge-output-format mp4 -o \"$out\" \"$1\"; " +
            "fi; " +
            "echo \"$out\"";

        Proc.runCommand("streamWallpaper-cache", ["sh", "-c", script, "_", url, fmt], function(stdout, exitCode) {
            if (myGen !== generation) return;
            const path = (stdout || "").trim().split("\n").pop().trim();
            if (exitCode !== 0 || !path) {
                statusText = "error";
                errorMessage = "Failed to cache loop locally.";
                ToastService.showError("Stream Wallpaper", errorMessage, "", pluginId);
                publishState();
                return;
            }
            cachedPath = path;
            restoreDmsWallpaperPrefs();
            SessionData.setWallpaper(path);
            statusText = "playing";
            resolvedTitle = "Cached: " + path.split("/").pop();
            pushHistory(url, resolvedTitle);
            publishState();
        }, 0);
    }

    function playUrl(rawUrl) {
        const url = (rawUrl || "").trim();
        if (!url) {
            return "error: empty url";
        }
        if (stopOnBattery && isOnBattery()) {
            suspendedForBattery = true;
            statusText = "error";
            errorMessage = "Blocked by Stop on Battery setting.";
            publishState();
            return "error: on battery";
        }

        generation += 1;
        retryCount = 0;
        const myGen = generation;
        currentUrl = url;
        lastUrl = url;
        errorMessage = "";
        resolvedTitle = url;
        suspendedForBattery = false;
        statusText = "resolving";
        publishState();

        if (pluginService) {
            pluginService.savePluginData(pluginId, "lastUrl", url);
        }

        if (cacheLocally && !isDirectMediaUrl(url)) {
            cacheLoopAndApply(url, myGen);
            return "caching";
        }

        if (isDirectMediaUrl(url)) {
            pushHistory(url, url.split("/").pop() || url);
            launchMpvpaper(url, "", myGen);
            return "playing";
        }

        // Resolve via yt-dlp safely (array args, no shell interpolation of URL).
        const fmt = muted
            ? ("bestvideo[height<=" + maxHeight + "]/best[height<=" + maxHeight + "]/best")
            : ("bestvideo[height<=" + maxHeight + "]+bestaudio/best[height<=" + maxHeight + "]/best");

        Proc.runCommand("streamWallpaper-ytdlp", [
            "yt-dlp", "--no-playlist", "--get-title", "-f", fmt, "-g", url
        ], function(stdout, exitCode) {
            if (myGen !== generation) return;
            const lines = (stdout || "").split("\n").map(function(l) { return l.trim(); }).filter(Boolean);
            if (exitCode !== 0 || lines.length === 0) {
                statusText = "error";
                errorMessage = "yt-dlp could not resolve stream URL.";
                ToastService.showError("Stream Wallpaper", errorMessage, "", pluginId);
                publishState();
                return;
            }
            const httpLines = [];
            let firstHttpIdx = -1;
            for (let i = 0; i < lines.length; i++) {
                if (lines[i].startsWith("http://") || lines[i].startsWith("https://")) {
                    if (firstHttpIdx === -1) firstHttpIdx = i;
                    httpLines.push(lines[i]);
                }
            }
            if (httpLines.length === 0) {
                statusText = "error";
                errorMessage = "No playable HTTP/HLS URL returned by yt-dlp.";
                publishState();
                return;
            }
            const title = firstHttpIdx > 0 ? lines[0] : url;
            const mediaUrl = httpLines[0];
            const audioUrl = httpLines.length > 1 ? httpLines[1] : "";
            resolvedTitle = title;
            pushHistory(url, title);
            launchMpvpaper(mediaUrl, audioUrl, myGen);
        }, 0);

        return "resolving";
    }

    function stopStream(clearLast) {
        generation += 1;
        sendIpc(JSON.stringify({ command: ["quit"] }));
        if (mpvProcess.running) {
            mpvProcess.running = false;
        }
        killStaleMpvpaper(null);
        restoreDmsWallpaperPrefs();
        if (clearLast) {
            currentUrl = "";
            resolvedUrl = "";
            resolvedTitle = "";
            cachedPath = "";
        }
        isPaused = false;
        userPaused = false;
        statusText = "idle";
        errorMessage = "";
        publishState();
        return "stopped";
    }

    Process {
        id: mpvProcess
        running: false
        onExited: function(exitCode) {
            if (statusText === "playing" || statusText === "paused") {
                if (exitCode !== 0 && currentUrl.length > 0 && retryCount < 2) {
                    retryCount += 1;
                    retryTimer.restart();
                    return;
                }
                if (exitCode !== 0) {
                    statusText = "error";
                    errorMessage = "mpvpaper exited (code " + exitCode + ").";
                } else {
                    statusText = "idle";
                }
                restoreDmsWallpaperPrefs();
                publishState();
            }
        }
    }

    Timer {
        id: retryTimer
        interval: 2000
        repeat: false
        onTriggered: {
            if (currentUrl.length > 0) {
                const keepRetry = retryCount;
                playUrl(currentUrl);
                retryCount = keepRetry;
            }
        }
    }

    Timer {
        id: pauseSyncTimer
        interval: 600
        repeat: false
        onTriggered: {
            if (statusText === "playing" || statusText === "paused") {
                sendIpc(JSON.stringify({ command: ["set_property", "pause", isPaused] }));
            }
        }
    }

    Connections {
        target: pluginService
        function onPluginDataChanged(changedId) {
            if (changedId !== pluginId) return;
            const prevGpu = gpuMode;
            const prevScreen = targetScreen;
            const prevMuted = muted;
            const prevVol = volume;
            loadSettings();
            if (statusText === "playing" || statusText === "paused") {
                if (prevMuted !== muted) {
                    sendIpc(JSON.stringify({ command: ["set_property", "mute", muted] }));
                }
                if (prevVol !== volume) {
                    sendIpc(JSON.stringify({ command: ["set_property", "volume", volume] }));
                }
                if ((prevGpu !== gpuMode || prevScreen !== targetScreen) && currentUrl.length > 0) {
                    playUrl(currentUrl);
                }
            }
        }
    }

    Connections {
        target: IdleService
        function onIsShellLockedChanged() { syncPlaybackPauseState(); }
        function onMonitorsOffChanged() { syncPlaybackPauseState(); }
    }

    Connections {
        target: BatteryService
        function onIsPluggedInChanged() { syncPlaybackPauseState(); }
    }

    IpcHandler {
        target: "streamWallpaper"

        function play(url: string): string {
            return root.playUrl(url);
        }

        function stop(): string {
            return root.stopStream(true);
        }

        function togglePause(): string {
            if (root.statusText !== "playing" && root.statusText !== "paused") {
                return "idle";
            }
            root.userPaused = !root.userPaused;
            root.syncPlaybackPauseState();
            return root.isPaused ? "paused" : "playing";
        }

        function setVolume(percent: int): string {
            const clamped = Math.max(0, Math.min(100, percent));
            root.volume = clamped;
            if (root.pluginService) {
                root.pluginService.savePluginData(root.pluginId, "volume", clamped);
            }
            root.sendIpc(JSON.stringify({ command: ["set_property", "volume", clamped] }));
            root.publishState();
            return String(clamped);
        }

        function toggleMute(): string {
            root.muted = !root.muted;
            if (root.pluginService) {
                root.pluginService.savePluginData(root.pluginId, "muted", root.muted);
            }
            root.sendIpc(JSON.stringify({ command: ["set_property", "mute", root.muted] }));
            root.publishState();
            return root.muted ? "muted" : "unmuted";
        }

        function status(): string {
            return JSON.stringify({
                status: root.statusText,
                url: root.currentUrl,
                title: root.resolvedTitle,
                screen: root.activeScreen || root.targetScreen,
                paused: root.isPaused,
                muted: root.muted,
                volume: root.volume,
                gpuMode: root.gpuMode,
                error: root.errorMessage
            });
        }
    }

    Component.onCompleted: {
        loadSettings();
        Proc.runCommand("streamWallpaper-runtime-dir", [
            "sh", "-c", "printf '%s' \"${XDG_RUNTIME_DIR:-/run/user/$(id -u)}\""
        ], function(stdout) {
            const dir = (stdout || "").trim();
            if (dir.length > 0) {
                runtimeDir = dir;
            }
            killStaleMpvpaper(function() {
                loadSettings();
                if (resumeOnStartup && lastUrl.length > 0) {
                    playUrl(lastUrl);
                }
            });
        }, 0);
    }

    Component.onDestruction: {
        stopStream(false);
    }
}
