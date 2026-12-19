#!/usr/bin/env bash
set -euo pipefail

BIN_PATH="${HOME}/.local/bin/deskpresent"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}"
CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/deskpresent"
AUTOSTART_FILE="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart/deskpresent.desktop"

echo "==> Uninstalling DeskPresent..."
if [ -x "${BIN_PATH}" ]; then
    "${BIN_PATH}" --quit >/dev/null 2>&1 || true
fi
pkill -x deskpresent >/dev/null 2>&1 || true

rm -f "${BIN_PATH}" \
      "${DATA_DIR}/applications/deskpresent.desktop" \
      "${DATA_DIR}/icons/hicolor/256x256/apps/deskpresent.png" \
      "${AUTOSTART_FILE}"

if [ "${1:-}" = "--purge" ]; then
    rm -rf "${CONFIG_DIR}"
    echo "==> Removed DeskPresent and all config/wallpapers (${CONFIG_DIR})."
else
    echo "==> DeskPresent removed. Config/wallpapers kept at ${CONFIG_DIR} (pass --purge to delete)."
fi
