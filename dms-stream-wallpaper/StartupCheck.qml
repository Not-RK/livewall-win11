import QtQuick
import qs.Common

QtObject {
    id: root

    readonly property var requiredBins: ["mpvpaper", "yt-dlp", "ffmpeg", "socat"]

    function check(done) {
        const script =
            "missing=''; " +
            "for b in mpvpaper yt-dlp ffmpeg socat; do " +
            "  command -v \"$b\" >/dev/null 2>&1 || missing=\"$missing $b\"; " +
            "done; " +
            "echo \"$missing\"";

        Proc.runCommand("streamWallpaper-startup-check", ["sh", "-c", script], function(stdout, exitCode) {
            const missing = (stdout || "").trim();
            if (exitCode !== 0) {
                done({
                    title: "Stream Wallpaper check failed",
                    details: "Could not verify required binaries (mpvpaper, yt-dlp, ffmpeg, socat)."
                });
                return;
            }
            if (missing.length > 0) {
                done({
                    title: "Missing dependencies for Stream Wallpaper",
                    details: "Install missing tools: " + missing + "\nOn Arch/CachyOS: sudo pacman -S mpvpaper yt-dlp ffmpeg socat"
                });
                return;
            }
            done(null);
        }, 0);
    }
}
