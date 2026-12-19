#!/usr/bin/env bash
set -euo pipefail

APP_NAME="DeskPresent"
BIN_NAME="deskpresent"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

INSTALL_BIN_DIR="${HOME}/.local/bin"
INSTALL_BIN="${INSTALL_BIN_DIR}/${BIN_NAME}"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}"
ICON_DIR="${DATA_DIR}/icons/hicolor/256x256/apps"
APP_DIR="${DATA_DIR}/applications"
CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/deskpresent"
TOOLS_DIR="${CONFIG_DIR}/tools"

have() { command -v "$1" >/dev/null 2>&1; }

echo "==> Installing ${APP_NAME}..."

if [ ! -f "${SCRIPT_DIR}/DeskPresent" ]; then
    echo "Error: DeskPresent binary not found next to install.sh" >&2
    exit 1
fi

# 1. Detect missing dependencies (skip anything already installed)
NEED_MPV=0
NEED_FFMPEG=0
NEED_YTDLP=0
NEED_MPVPAPER=0

have mpv || NEED_MPV=1
have ffmpeg || NEED_FFMPEG=1
have yt-dlp || [ -x "${TOOLS_DIR}/yt-dlp" ] || NEED_YTDLP=1
if [ -n "${WAYLAND_DISPLAY:-}" ] || [ "${XDG_SESSION_TYPE:-}" = "wayland" ]; then
    have mpvpaper || NEED_MPVPAPER=1
fi

echo "==> Dependency check:"
[ "${NEED_MPV}" -eq 0 ] && echo "  [ok] mpv already installed" || echo "  [missing] mpv"
[ "${NEED_FFMPEG}" -eq 0 ] && echo "  [ok] ffmpeg already installed" || echo "  [missing] ffmpeg"
[ "${NEED_YTDLP}" -eq 0 ] && echo "  [ok] yt-dlp already installed" || echo "  [missing] yt-dlp"
if [ -n "${WAYLAND_DISPLAY:-}" ] || [ "${XDG_SESSION_TYPE:-}" = "wayland" ]; then
    [ "${NEED_MPVPAPER}" -eq 0 ] && echo "  [ok] mpvpaper already installed" || echo "  [missing] mpvpaper (Wayland background)"
fi

install_pkg_list() {
    local pkgs=("$@")
    [ "${#pkgs[@]}" -eq 0 ] && return 0

    if have pacman; then
        echo "==> Installing via pacman: ${pkgs[*]}"
        sudo pacman -S --needed --noconfirm "${pkgs[@]}" || true
    elif have dnf; then
        echo "==> Installing via dnf: ${pkgs[*]}"
        sudo dnf install -y "${pkgs[@]}" || true
    elif have apt-get; then
        echo "==> Installing via apt-get: ${pkgs[*]}"
        sudo apt-get update && sudo apt-get install -y "${pkgs[@]}" || true
    else
        echo "Warning: No supported package manager (pacman/dnf/apt-get) found for: ${pkgs[*]}"
    fi
}

REPO_PKGS=()
[ "${NEED_MPV}" -eq 1 ] && REPO_PKGS+=(mpv)
[ "${NEED_FFMPEG}" -eq 1 ] && REPO_PKGS+=(ffmpeg)

if [ "${#REPO_PKGS[@]}" -gt 0 ]; then
    install_pkg_list "${REPO_PKGS[@]}"
fi

# Install mpvpaper on Wayland if missing (pacman repo or AUR helper)
if [ "${NEED_MPVPAPER}" -eq 1 ]; then
    if have pacman; then
        if pacman -Si mpvpaper >/dev/null 2>&1; then
            sudo pacman -S --needed --noconfirm mpvpaper
        elif have yay; then
            yay -S --needed --noconfirm mpvpaper
        elif have paru; then
            paru -S --needed --noconfirm mpvpaper
        else
            echo "Warning: mpvpaper not in official repos and yay/paru not found."
            echo "         Install an AUR helper or build mpvpaper manually for Wayland background support."
        fi
    elif have dnf; then
        sudo dnf install -y mpvpaper || echo "Warning: mpvpaper unavailable in dnf repos; install manually for Wayland background."
    elif have apt-get; then
        sudo apt-get install -y mpvpaper || echo "Warning: mpvpaper unavailable in apt repos; install manually for Wayland background."
    fi
fi

# Install yt-dlp into DeskPresent's local tools folder if still missing
if [ "${NEED_YTDLP}" -eq 1 ] && ! have yt-dlp && [ ! -x "${TOOLS_DIR}/yt-dlp" ]; then
    mkdir -p "${TOOLS_DIR}"
    echo "==> Downloading yt-dlp to ${TOOLS_DIR}/yt-dlp..."
    if have curl; then
        curl -fL "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux" -o "${TOOLS_DIR}/yt-dlp"
        chmod +x "${TOOLS_DIR}/yt-dlp"
    elif have wget; then
        wget -O "${TOOLS_DIR}/yt-dlp" "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux"
        chmod +x "${TOOLS_DIR}/yt-dlp"
    else
        echo "Warning: curl/wget not found; DeskPresent will download yt-dlp on first Web Stream use."
    fi
fi

# 2. Stop running daemon if upgrading
if [ -x "${INSTALL_BIN}" ]; then
    "${INSTALL_BIN}" --quit >/dev/null 2>&1 || true
fi
pkill -x "${BIN_NAME}" >/dev/null 2>&1 || true

# 3. Install binary, icon, and desktop launcher entry
mkdir -p "${INSTALL_BIN_DIR}" "${ICON_DIR}" "${APP_DIR}"
install -m 755 "${SCRIPT_DIR}/DeskPresent" "${INSTALL_BIN}"
if [ -f "${SCRIPT_DIR}/icon.png" ]; then
    install -m 644 "${SCRIPT_DIR}/icon.png" "${ICON_DIR}/deskpresent.png"
fi

cat > "${APP_DIR}/deskpresent.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=DeskPresent
Comment=Lightweight Live Video Wallpaper Manager
Exec=${INSTALL_BIN}
Icon=deskpresent
Terminal=false
Categories=Utility;AudioVideo;
StartupNotify=true
EOF

have update-desktop-database && update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
have gtk-update-icon-cache && gtk-update-icon-cache -f -t "${DATA_DIR}/icons/hicolor" >/dev/null 2>&1 || true

echo ""
echo "==> ${APP_NAME} installed cleanly!"
echo "    Binary : ${INSTALL_BIN}"
echo "    Launch : Run 'deskpresent' or open 'DeskPresent' from your app launcher."
if [[ ":${PATH}:" != *":${INSTALL_BIN_DIR}:"* ]]; then
    echo "    Note   : Add '${INSTALL_BIN_DIR}' to PATH if 'deskpresent' is not found in terminal."
fi
