#!/usr/bin/env bash
set -euo pipefail

if (( $# != 3 )); then
    printf 'Usage: %s SATRA_BINARY LIBRARIES_DIRECTORY OUTPUT_DIRECTORY\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
binary="$(realpath -- "$1")"
libraries="$(realpath -- "$2")"
mkdir -p -- "$3"
output="$(cd -- "$3" && pwd)"
work="$(mktemp -d "$output/.flatpak.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
app_id=app.satra.Satra
runtime="${SATRA_FLATPAK_RUNTIME:-25.08}"
branch=stable

flatpak build-init "$work/build" "$app_id" org.freedesktop.Sdk org.freedesktop.Platform "$runtime"
install -D -m 755 "$binary" "$work/build/files/bin/satra-slint"
install -D -m 644 "$root/assets/satra.svg" "$work/build/files/share/icons/hicolor/scalable/apps/$app_id.svg"
install -D -m 644 "$root/LICENSE" "$work/build/files/share/licenses/satra/LICENSE"
desktop="$work/build/files/share/applications/$app_id.desktop"
mkdir -p -- "$(dirname "$desktop")" "$work/build/files/lib"
sed "s/^Icon=satra$/Icon=$app_id/" "$root/assets/satra.desktop" > "$desktop"
cp -a -- "$libraries"/. "$work/build/files/lib/"
flatpak build-finish "$work/build" --command=satra-slint \
    --share=ipc --share=network --socket=wayland --socket=fallback-x11 --socket=pulseaudio \
    --device=dri --filesystem=xdg-videos:create \
    --talk-name=org.freedesktop.secrets --own-name='org.mpris.MediaPlayer2.app.satra.Satra.*'
flatpak build-export "$work/repo" "$work/build" "$branch"
flatpak build-bundle "$work/repo" "$work/Satra.flatpak" "$app_id" "$branch"
mv -f -- "$work/Satra.flatpak" "$output/"
