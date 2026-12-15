#!/usr/bin/env bash
set -euo pipefail

if (( $# < 1 || $# > 2 )); then
    printf 'Usage: %s OUTPUT_DIRECTORY [LIBMPV_DIRECTORY]\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p -- "$1"
output="$(cd -- "$1" && pwd)"
if [[ -e "$output/akaru.app" ]]; then
    printf 'The output directory already contains akaru.app. Choose another directory.\n' >&2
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
contents="$work/akaru.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/Resources" "$work/akaru.iconset"
export AKARU_MPV_LIB_DIR="$libmpv"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=line-tables-only

cd -- "$root"
cargo build --locked -p akaru-slint --release
install -m 755 "$CARGO_TARGET_DIR/release/akaru-slint" "$contents/MacOS/akaru-slint"
install -m 644 "$root/packaging/macos/Info.plist" "$contents/Info.plist"
install -m 644 "$root/LICENSE" "$contents/Resources/LICENSE"
"$root/packaging/copy-asset-notices.sh" "$contents/Resources/ThirdPartyLicenses"
python3 "$root/packaging/macos/bundle-libraries.py" "$contents/MacOS/akaru-slint" "$contents/Frameworks" "$libmpv"

# The macOS artwork follows Apple's icon grid: an inset tile with a drop shadow.
icon_svg="$root/assets/akaru-macos.svg"
render_icon() {
    if command -v rsvg-convert >/dev/null; then
        rsvg-convert --background-color=none -w "$1" -h "$1" -o "$2" "$icon_svg"
    else
        magick -background none -density 300 "$icon_svg" -resize "$1x$1" "$2"
    fi
}
for size in 16 32 128 256 512; do
    render_icon "$size" "$work/akaru.iconset/icon_${size}x${size}.png"
    render_icon $((size * 2)) "$work/akaru.iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns -o "$contents/Resources/akaru.icns" "$work/akaru.iconset"

# Keychain access is granted to a code signature. Ad-hoc signatures change on
# every build, so macOS would ask for the login password again after each
# rebuild. A local Apple Development certificate keeps the signature stable,
# so it is used when present; AKARU_CODESIGN_IDENTITY=- forces ad-hoc.
identity="${AKARU_CODESIGN_IDENTITY:-}"
local_identity=""
if [[ -z "$identity" ]]; then
    local_identity="$(security find-identity -v -p codesigning 2>/dev/null \
        | awk -F'"' '/"Apple Development: /{print $2; exit}')"
    identity="-"
fi
if [[ -n "$local_identity" ]]; then
    echo "Signing with $local_identity"
    for library in "$contents/Frameworks/"*.dylib; do
        codesign --force --sign "$local_identity" "$library"
    done
    codesign --force --sign "$local_identity" "$work/akaru.app"
elif [[ "$identity" == "-" ]]; then
    for library in "$contents/Frameworks/"*.dylib; do
        codesign --force --sign - "$library"
    done
    codesign --force --sign - "$work/akaru.app"
else
    for library in "$contents/Frameworks/"*.dylib; do
        codesign --force --timestamp --options runtime --sign "$identity" "$library"
    done
    codesign --force --timestamp --options runtime --sign "$identity" "$work/akaru.app"
fi
codesign --verify --deep --strict "$work/akaru.app"
mv -- "$work/akaru.app" "$output/"
