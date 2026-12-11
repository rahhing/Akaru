#!/usr/bin/env bash
set -euo pipefail

if (( $# != 2 )); then
    printf 'Usage: %s SATRA_BINARY OUTPUT_DIRECTORY\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
binary="$(realpath -- "$1")"
mkdir -p -- "$2"
output="$(cd -- "$2" && pwd)"
work="$(mktemp -d "$output/.appimage.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT

cd -- "$work"
"${LINUXDEPLOY:-linuxdeploy}" --appdir "$work/AppDir" --executable "$binary" \
    --desktop-file "$root/assets/satra.desktop" --icon-file "$root/assets/satra.svg"
install -D -m 644 "$root/LICENSE" "$work/AppDir/usr/share/licenses/satra/LICENSE"
"${APPIMAGETOOL:-appimagetool}" "$work/AppDir" "$work/Satra-$(uname -m).AppImage"
mv -f -- "$work"/Satra-*.AppImage "$output/"
