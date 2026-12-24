#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."

case "${AKARU_DEVICE:-iphone}" in
    iphone) pattern="iPhone" ;;
    ipad) pattern="iPad" ;;
    *) echo "AKARU_DEVICE must be iphone or ipad." >&2; exit 1 ;;
esac

for tool in cargo xcodegen xcodebuild; do
    command -v "$tool" >/dev/null || { echo "$tool is needed." >&2; exit 1; }
done

pick_device() {
    xcrun simctl list devices available | awk -v kind="$pattern" -v state="$1" -F '[()]' \
        '$0 ~ kind && $0 ~ state && !found { print $(NF-3); found = 1 }'
}

device="${AKARU_SIMULATOR:-$(pick_device Booted)}"
device="${device:-$(pick_device Shutdown)}"
[[ -n "$device" ]] || { echo "No $pattern simulator. Create one in Xcode." >&2; exit 1; }

target=aarch64-apple-ios-sim
profile="${AKARU_PROFILE:-release}"
output="$PWD/target/ios-app"
phone="$output/phone"
icons="$phone/Assets.xcassets/AppIcon.appiconset"

export CARGO_TARGET_DIR="$output"
export CARGO_INCREMENTAL=0
export IPHONEOS_DEPLOYMENT_TARGET=18.0

mkdir -p -- "$icons"

cargo rustc --locked -p akaru-slint --lib --crate-type staticlib --profile "$profile" \
    --target "$target" -- --print "native-static-libs=$phone/libraries"

folder="$output/$target/${profile/#dev/debug}"
printf 'OTHER_LDFLAGS = $(inherited) -L%s -lakaru_slint %s\n' \
    "$folder" "$(tr '\n' ' ' < "$phone/libraries")" > "$phone/Rust.xcconfig"

if command -v rsvg-convert >/dev/null; then
    rsvg-convert -b '#000000' -w 1024 -h 1024 -o "$icons/akaru.png" assets/akaru.svg
else
    magick -background '#000000' -density 300 assets/akaru.svg -resize 1024x1024 -alpha remove "$icons/akaru.png"
fi
cat > "$icons/Contents.json" <<'JSON'
{
  "images": [
    { "filename": "akaru.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" }
  ],
  "info": { "author": "xcode", "version": 1 }
}
JSON

xcodegen generate --spec apple/Phone/project.yml --quiet
xcodebuild -project apple/Phone/AkaruPhone.xcodeproj -scheme AkaruPhone -configuration Debug \
    -destination "platform=iOS Simulator,id=$device" -derivedDataPath "$phone/DerivedData" \
    -quiet build

xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" -b >/dev/null
xcrun simctl install "$device" "$phone/DerivedData/Build/Products/Debug-iphonesimulator/Akaru.app"
xcrun simctl terminate "$device" app.akaru.mobile 2>/dev/null || true
xcrun simctl launch "$device" app.akaru.mobile "$@"
