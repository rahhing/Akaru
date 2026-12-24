#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 || $# > 3 )); then
    printf 'Usage: %s MPV_DEV_DIRECTORY OUTPUT_DIRECTORY [x86_64-pc-windows-gnu|x86_64-pc-windows-msvc]\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
mpv="$(cd -- "$1" && pwd)"
mkdir -p -- "$2"
output="$(cd -- "$2" && pwd)"
target="${3:-x86_64-pc-windows-gnu}"
dll="$mpv/libmpv-2.dll"
test -f "$dll"

work="$(mktemp -d "$output/.portable.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/link" "$work/Akaru"
export AKARU_MPV_LIB_DIR="$work/link"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=line-tables-only

{
    printf 'LIBRARY libmpv-2.dll\nEXPORTS\n'
    "${LLVM_READOBJ:-llvm-readobj}" --coff-exports "$dll" | awk '/^[[:space:]]*Name: mpv_/ {print "  " $2}'
} > "$work/link/mpv.def"
grep -q '^  mpv_create$' "$work/link/mpv.def"

case "$target" in
    x86_64-pc-windows-gnu)
        "${DLLTOOL:-llvm-dlltool}" -m i386:x86-64 -d "$work/link/mpv.def" -l "$work/link/libmpv.dll.a"
        ;;
    x86_64-pc-windows-msvc)
        if [[ -f "$mpv/mpv.lib" ]]; then
            cp -- "$mpv/mpv.lib" "$work/link/mpv.lib"
        else
            (
                cd -- "$work/link"
                "${MSVC_LIB:-lib.exe}" /nologo /machine:x64 /def:mpv.def /out:mpv.lib
            )
        fi
        ;;
    *)
        printf 'Unsupported Windows Rust target %s\n' "$target" >&2
        exit 2
        ;;
esac

cd -- "$root"
cargo build --locked -p akaru-slint --release --target "$target"
cargo build --locked -p akaru-ytdlp --release --target "$target"
cp -- "$CARGO_TARGET_DIR/$target/release/akaru-slint.exe" "$CARGO_TARGET_DIR/$target/release/akaru-ytdlp.exe" "$work/Akaru/"
cp -- "$mpv/"*.dll "$work/Akaru/"
cp -- "$root/LICENSE" "$work/Akaru/"
"$root/packaging/copy-asset-notices.sh" "$work/Akaru/AssetLicenses"
cp -- "$root/packaging/windows/Register-Url.ps1" "$work/Akaru/"
if [[ -d "$mpv/licenses" ]]; then
    cp -R -- "$mpv/licenses" "$work/Akaru/"
fi
for name in LICENSE LICENSE.txt COPYING COPYING.txt; do
    if [[ -f "$mpv/$name" ]]; then
        cp -- "$mpv/$name" "$work/Akaru/libmpv-$name"
    fi
done

(
    cd -- "$work"
    zip -qr "$work/Akaru-windows.zip" Akaru
)
mv -f -- "$work/Akaru-windows.zip" "$output/Akaru-windows.zip"
