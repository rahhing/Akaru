#!/usr/bin/env bash
set -euo pipefail

if (( $# < 1 || $# > 2 )); then
    printf 'Usage: %s OUTPUT_DIRECTORY [LIBMPV_DIRECTORY]\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p -- "$1"
output="$(cd -- "$1" && pwd)"
if [[ -e "$output/Akaru.app" ]]; then
    printf 'The output directory already contains Akaru.app. Choose another directory.\n' >&2
    exit 1
fi
if (( $# == 2 )); then
    libmpv="$2"
else
    libmpv="$(brew --prefix mpv)/lib"
fi
libmpv="$(cd -- "$libmpv" && pwd)"
test -f "$libmpv/libmpv.dylib"

work="$(mktemp -d "$output/.bundle.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
contents="$work/Akaru.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/Resources" "$work/Akaru.iconset"
export AKARU_MPV_LIB_DIR="$libmpv"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=line-tables-only

cd -- "$root"
cargo build --locked -p akaru-slint --release
install -m 755 "$CARGO_TARGET_DIR/release/akaru-slint" "$contents/MacOS/akaru-slint"
install -m 644 "$root/packaging/macos/Info.plist" "$contents/Info.plist"
install -m 644 "$root/LICENSE" "$contents/Resources/LICENSE"
python3 "$root/packaging/macos/bundle-libraries.py" "$contents/MacOS/akaru-slint" "$contents/Frameworks" "$libmpv"

for size in 16 32 128 256 512; do
    magick -background none "$root/assets/akaru.svg" -resize "${size}x${size}" "$work/Akaru.iconset/icon_${size}x${size}.png"
    double=$((size * 2))
    magick -background none "$root/assets/akaru.svg" -resize "${double}x${double}" "$work/Akaru.iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns -o "$contents/Resources/Akaru.icns" "$work/Akaru.iconset"

identity="${AKARU_CODESIGN_IDENTITY:--}"
if [[ "$identity" == "-" ]]; then
    for library in "$contents/Frameworks/"*.dylib; do
        codesign --force --sign - "$library"
    done
    codesign --force --sign - "$work/Akaru.app"
else
    for library in "$contents/Frameworks/"*.dylib; do
        codesign --force --timestamp --options runtime --sign "$identity" "$library"
    done
    codesign --force --timestamp --options runtime --sign "$identity" "$work/Akaru.app"
fi
codesign --verify --deep --strict "$work/Akaru.app"
mv -- "$work/Akaru.app" "$output/"
