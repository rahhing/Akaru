#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
gallery_dir="$root/apple/Gallery"
out_dir="$root/docs/akaru-next/ios-shots/gallery"
derived_dir="$(mktemp -d "${TMPDIR:-/tmp}/akaru-gallery-shots.XXXXXXXX")"
trap 'rm -rf -- "$derived_dir"' EXIT

if ! command -v xcodegen >/dev/null 2>&1; then
    echo "xcodegen is required (brew install xcodegen)" >&2
    exit 1
fi

mkdir -p "$out_dir"

pushd "$gallery_dir" >/dev/null
xcodegen generate >/dev/null
xcodebuild \
    -project AkaruGallery.xcodeproj \
    -scheme AkaruGallery \
    -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$derived_dir" \
    build >/dev/null
popd >/dev/null

app_path="$derived_dir/Build/Products/Debug-iphonesimulator/AkaruGallery.app"

find_simulator() {
    local family="$1"
    xcrun simctl list devices available -j | python3 -c '
import json, sys
family = sys.argv[1]
data = json.load(sys.stdin)
candidates = []
for runtime, devices in data.get("devices", {}).items():
    if "iOS" not in runtime:
        continue
    for d in devices:
        if d.get("isAvailable") and family in d.get("name", ""):
            candidates.append((d.get("state") == "Booted", d.get("name", ""), d["udid"]))
candidates.sort(key=lambda item: (not item[0], item[1]))
if candidates:
    print(candidates[0][2])
' "$family"
}

capture_device() {
    local udid="$1"
    local suffix="$2"
    local pages=(
        "01-tokens"
        "02-buttons-badges"
        "03-cards-rails"
        "04-hero-banner"
        "05-navigation"
        "06-settings-forms"
        "07-states-toasts"
        "08-themes"
    )

    xcrun simctl boot "$udid" >/dev/null 2>&1 || true
    xcrun simctl bootstatus "$udid" -b
    xcrun simctl install "$udid" "$app_path"

    for page in "${pages[@]}"; do
        xcrun simctl terminate "$udid" com.akaru.gallery >/dev/null 2>&1 || true
        xcrun simctl launch "$udid" com.akaru.gallery --page "$page" --theme default --screenshot >/dev/null
        sleep 2
        xcrun simctl io "$udid" screenshot "$out_dir/${page}${suffix}.png" >/dev/null
    done
}

iphone_udid="$(find_simulator "iPhone")"
ipad_udid="$(find_simulator "iPad")"

if [[ -n "$iphone_udid" ]]; then
    capture_device "$iphone_udid" ""
fi

if [[ -n "$ipad_udid" ]]; then
    capture_device "$ipad_udid" "-ipad"
fi
