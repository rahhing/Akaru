#!/usr/bin/env bash
set -euo pipefail

if (( $# != 3 )); then
    printf 'Usage: %s AKARU_BINARY LIBRARIES_DIRECTORY OUTPUT_DIRECTORY\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
binary="$(realpath -- "$1")"
libraries="$(realpath -- "$2")"
mkdir -p -- "$3"
output="$(cd -- "$3" && pwd)"
work="$(mktemp -d "$output/.flatpak.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
app_id=app.akaru.Akaru
runtime="${AKARU_FLATPAK_RUNTIME:-25.08}"
branch=stable

flatpak build-init "$work/build" "$app_id" org.freedesktop.Sdk org.freedesktop.Platform "$runtime"
install -D -m 755 "$binary" "$work/build/files/bin/akaru-slint"
install -D -m 644 "$root/assets/akaru.svg" "$work/build/files/share/icons/hicolor/scalable/apps/$app_id.svg"
install -D -m 644 "$root/LICENSE" "$work/build/files/share/licenses/akaru/LICENSE"
"$root/packaging/copy-asset-notices.sh" "$work/build/files/share/licenses/akaru/third-party"
desktop="$work/build/files/share/applications/$app_id.desktop"
mkdir -p -- "$(dirname "$desktop")" "$work/build/files/lib"
sed "s/^Icon=akaru$/Icon=$app_id/" "$root/assets/akaru.desktop" > "$desktop"
cp -a -- "$libraries"/. "$work/build/files/lib/"
install -D -m 755 "$(dirname -- "$binary")/akaru-ytdlp" "$work/build/files/lib/akaru/akaru-ytdlp"
flatpak build-finish "$work/build" --command=akaru-slint \
    --share=ipc --share=network --socket=wayland --socket=fallback-x11 --socket=pulseaudio \
    --device=dri --filesystem=xdg-videos:create \
    --talk-name=org.freedesktop.secrets --own-name='org.mpris.MediaPlayer2.app.akaru.Akaru.*'
flatpak build-export "$work/repo" "$work/build" "$branch"
flatpak build-bundle "$work/repo" "$work/Akaru.flatpak" "$app_id" "$branch"
mv -f -- "$work/Akaru.flatpak" "$output/"
