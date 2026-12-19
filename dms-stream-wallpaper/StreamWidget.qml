import QtQuick
import QtQuick.Controls
import Quickshell
import qs.Common
import qs.Services
import qs.Widgets
import qs.DCommon.Widgets
import qs.Modules.Plugins

PluginComponent {
    id: root

    property string pluginId: "streamWallpaper"

    readonly property bool serviceEnabled: Boolean(PluginService.getGlobalVar(pluginId, "serviceEnabled", true))
    readonly property string streamStatus: PluginService.getGlobalVar(pluginId, "status", "idle")
    readonly property string streamTitle: PluginService.getGlobalVar(pluginId, "resolvedTitle", "")
    readonly property string streamUrl: PluginService.getGlobalVar(pluginId, "currentUrl", "")
    readonly property string streamError: PluginService.getGlobalVar(pluginId, "errorMessage", "")
    readonly property string activeScreen: PluginService.getGlobalVar(pluginId, "activeScreen", "")
    readonly property bool isPaused: Boolean(PluginService.getGlobalVar(pluginId, "isPaused", false))
    readonly property bool isMuted: Boolean(PluginService.getGlobalVar(pluginId, "muted", true))
    readonly property int currentVolume: Number(PluginService.getGlobalVar(pluginId, "volume", 50))
    readonly property string gpuMode: PluginService.getGlobalVar(pluginId, "gpuMode", "intel")
    readonly property var historyList: {
        const h = PluginService.getGlobalVar(pluginId, "history", []);
        return Array.isArray(h) ? h : [];
    }
    readonly property var storePresets: {
        const s = PluginService.getGlobalVar(pluginId, "storePresets", []);
        return Array.isArray(s) ? s : [];
    }

    readonly property bool isActive: streamStatus === "playing" || streamStatus === "paused" || streamStatus === "resolving"

    function callDaemon(args, debounceMs) {
        Proc.runCommand("streamWallpaper-ui-" + (args[0] || "cmd"), ["dms", "ipc", "call", "streamWallpaper"].concat(args), function() {}, debounceMs || 0);
    }

    // Default pill fallback
    pillIcon: streamStatus === "paused" ? "pause_circle" : (streamStatus === "playing" ? "live_tv" : "play_circle")
    pillText: streamStatus === "resolving" ? "Loading..." : (streamStatus === "playing" ? "Live" : (streamStatus === "paused" ? "Paused" : "Stream"))
    pillActive: isActive

    // Control Center metadata
    ccWidgetIcon: isActive ? "live_tv" : "play_circle"
    ccWidgetPrimaryText: "Stream Wallpaper"
    ccWidgetSecondaryText: {
        if (streamStatus === "playing") return (streamTitle || "Playing") + " · " + gpuMode.toUpperCase();
        if (streamStatus === "paused") return "Paused · " + gpuMode.toUpperCase();
        if (streamStatus === "resolving") return "Resolving stream...";
        if (streamStatus === "error") return streamError || "Stream error";
        return "Idle";
    }
    ccWidgetIsActive: streamStatus === "playing"
    ccWidgetIsToggle: true

    onCcWidgetToggled: {
        if (streamStatus === "playing" || streamStatus === "paused") {
            callDaemon(["togglePause"]);
        } else if (streamUrl.length > 0) {
            callDaemon(["play", streamUrl]);
        }
    }

    horizontalBarPill: Component {
        Row {
            spacing: Theme.spacingXS

            DIcon {
                name: root.streamStatus === "paused" ? "pause_circle" : (root.streamStatus === "error" ? "error" : "live_tv")
                size: Theme.iconSizeSmall
                color: root.streamStatus === "error" ? Theme.error : (root.isActive ? Theme.primary : Theme.onSurfaceVariant)
                anchors.verticalCenter: parent.verticalCenter
            }

            StyledText {
                text: {
                    if (root.streamStatus === "resolving") return "...";
                    if (root.streamStatus === "playing") return "LIVE";
                    if (root.streamStatus === "paused") return "PAUSED";
                    if (root.streamStatus === "error") return "ERR";
                    return "Stream";
                }
                font.pixelSize: Theme.fontSizeSmall
                color: root.streamStatus === "error" ? Theme.error : (root.isActive ? Theme.onSurface : Theme.onSurfaceVariant)
                anchors.verticalCenter: parent.verticalCenter
            }
        }
    }

    verticalBarPill: Component {
        Column {
            spacing: Theme.spacingXS

            DIcon {
                name: root.streamStatus === "paused" ? "pause_circle" : (root.streamStatus === "error" ? "error" : "live_tv")
                size: Theme.iconSizeSmall
                color: root.streamStatus === "error" ? Theme.error : (root.isActive ? Theme.primary : Theme.onSurfaceVariant)
                anchors.horizontalCenter: parent.horizontalCenter
            }
        }
    }

    popoutWidth: 370
    popoutHeight: 450

    popoutContent: Component {
        PopoutComponent {
            id: popout
            property bool showCurated: false
            headerText: "Stream Wallpaper"
            detailsText: {
                if (!root.serviceEnabled || root.streamStatus === "off") return "Service OFF · 0% GPU & RAM";
                if (root.streamStatus === "playing") return (root.activeScreen || "eDP-1") + " · " + root.gpuMode.toUpperCase();
                if (root.streamStatus === "paused") return "Paused · " + root.gpuMode.toUpperCase();
                if (root.streamStatus === "resolving") return "Resolving with yt-dlp...";
                if (root.streamStatus === "error") return root.streamError || "Error";
                return "Idle · isolated mpvpaper";
            }

            Column {
                width: parent.width
                spacing: Theme.spacingM

                // URL Input Row
                Row {
                    width: parent.width
                    spacing: Theme.spacingS

                    DTextField {
                        id: urlInput
                        width: parent.width - playBtn.width - Theme.spacingS
                        placeholderText: "YouTube / Twitch / HLS / MP4 URL..."
                        text: root.streamUrl
                        onAccepted: {
                            const u = text.trim();
                            if (u.length > 0) root.callDaemon(["play", u]);
                        }
                    }

                    DButton {
                        id: playBtn
                        text: "Play"
                        onClicked: {
                            const u = urlInput.text.trim();
                            if (u.length > 0) root.callDaemon(["play", u]);
                        }
                    }
                }

                // Active stream status card
                StyledRect {
                    width: parent.width
                    height: statusCol.implicitHeight + Theme.spacingM * 2
                    radius: Theme.cornerRadius
                    color: Theme.cardSurface
                    border.width: 1
                    border.color: root.streamStatus === "error" ? Theme.error : Theme.outline

                    Column {
                        id: statusCol
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.margins: Theme.spacingM
                        spacing: Theme.spacingS

                        StyledText {
                            width: parent.width
                            text: root.streamTitle.length > 0 ? root.streamTitle : "No active stream"
                            font.pixelSize: Theme.fontSizeMedium
                            color: Theme.onSurface
                            elide: Text.ElideRight
                        }

                        Row {
                            width: parent.width
                            spacing: Theme.spacingS

                            DButton {
                                text: root.serviceEnabled ? "Live: ON" : "Live: OFF"
                                onClicked: root.callDaemon(["toggleService"])
                            }

                            DButton {
                                text: root.isPaused ? "Resume" : "Pause"
                                enabled: root.streamStatus === "playing" || root.streamStatus === "paused"
                                onClicked: root.callDaemon(["togglePause"])
                            }

                            DButton {
                                text: root.isMuted ? "Unmute" : "Mute"
                                onClicked: root.callDaemon(["toggleMute"])
                            }

                            DButton {
                                text: "Stop"
                                enabled: root.isActive
                                onClicked: root.callDaemon(["stop"])
                            }
                        }

                        Row {
                            width: parent.width
                            spacing: Theme.spacingS

                            StyledText {
                                text: "Vol " + root.currentVolume + "%"
                                font.pixelSize: Theme.fontSizeSmall
                                color: Theme.onSurfaceVariant
                                width: 58
                                anchors.verticalCenter: parent.verticalCenter
                            }

                            Slider {
                                width: parent.width - 58 - Theme.spacingS
                                from: 0
                                to: 100
                                stepSize: 5
                                value: root.currentVolume
                                onMoved: root.callDaemon(["setVolume", String(Math.round(value))], 60)
                            }
                        }
                    }
                }

                // History / DeskPresent Curated Store Switcher
                Row {
                    width: parent.width
                    spacing: Theme.spacingS

                    DButton {
                        text: "Recent (" + root.historyList.length + ")"
                        onClicked: popout.showCurated = false
                    }

                    DButton {
                        text: "DeskPresent Store (" + root.storePresets.length + ")"
                        onClicked: popout.showCurated = true
                    }
                }

                Column {
                    width: parent.width
                    spacing: Theme.spacingXS

                    Repeater {
                        model: popout.showCurated ? Math.min(root.storePresets.length, 4) : Math.min(root.historyList.length, 4)
                        delegate: StyledRect {
                            required property int index
                            readonly property var item: popout.showCurated
                                ? (root.storePresets[index] || {})
                                : (root.historyList[index] || {})
                            width: parent.width
                            height: 30
                            radius: Theme.cornerRadiusS
                            color: Theme.chipSurface

                            Row {
                                anchors.fill: parent
                                anchors.leftMargin: Theme.spacingS
                                anchors.rightMargin: Theme.spacingS
                                spacing: Theme.spacingXS

                                DIcon {
                                    name: "history"
                                    size: Theme.iconSizeSmall
                                    color: Theme.onSurfaceVariant
                                    anchors.verticalCenter: parent.verticalCenter
                                }

                                StyledText {
                                    width: parent.width - Theme.iconSizeSmall - Theme.spacingXS
                                    text: item.title || item.url || ""
                                    font.pixelSize: Theme.fontSizeSmall
                                    color: Theme.onSurface
                                    elide: Text.ElideRight
                                    anchors.verticalCenter: parent.verticalCenter
                                }
                            }

                            StateLayer {
                                anchors.fill: parent
                                onClicked: {
                                    if (item.url) {
                                        urlInput.text = item.url;
                                        root.callDaemon(["play", item.url]);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
