#!/usr/bin/env bash
set -euo pipefail

if (( $# != 2 )); then
    printf 'Usage: %s AKARU_BINARY OUTPUT_DIRECTORY\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
binary="$(realpath -- "$1")"
baseline="${AKARU_GLIBC_MAX:-}"
if [[ ! "$baseline" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
    printf 'Set AKARU_GLIBC_MAX to the glibc version of the oldest supported Linux baseline.\n' >&2
    exit 2
fi
source "$root/packaging/linux/check-glibc.sh"
check_glibc "$baseline" "$binary"
mkdir -p -- "$2"
output="$(cd -- "$2" && pwd)"
work="$(mktemp -d "$output/.appimage.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT

cd -- "$work"
"${LINUXDEPLOY:-linuxdeploy}" --appdir "$work/AppDir" --executable "$binary" \
    --desktop-file "$root/assets/akaru.desktop" --icon-file "$root/assets/akaru.svg"
install -D -m 755 "$(dirname -- "$binary")/akaru-ytdlp" "$work/AppDir/usr/lib/akaru/akaru-ytdlp"
while IFS= read -r -d '' candidate; do
    if [[ "$(od -An -tx1 -N4 -- "$candidate" | tr -d ' \n')" == 7f454c46 ]]; then
        check_glibc "$baseline" "$candidate"
    fi
done < <(find "$work/AppDir" -type f \( -perm /111 -o -name '*.so*' \) -print0)
install -D -m 644 "$root/LICENSE" "$work/AppDir/usr/share/licenses/akaru/LICENSE"
"$root/packaging/copy-asset-notices.sh" "$work/AppDir/usr/share/licenses/akaru/third-party"
"${APPIMAGETOOL:-appimagetool}" "$work/AppDir" "$work/Akaru-$(uname -m).AppImage"
mv -f -- "$work"/Akaru-*.AppImage "$output/"
