#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/../.."

family=${AKARU_DEVICE:-iphone}
derived="$PWD/target/ios-app/DerivedData"
bundle=app.akaru.ios

case "$family" in
    iphone) pattern="iPhone" ;;
    ipad) pattern="iPad" ;;
    *) echo "AKARU_DEVICE must be iphone or ipad." >&2; exit 1 ;;
esac

pick_device() {
    local state=$1

    xcrun simctl list devices available | awk -v kind="$pattern" -v state="$state" -F '[()]' \
        '$0 ~ kind && $0 ~ state && !found { print $(NF-3); found = 1 }'
}

device=${AKARU_SIMULATOR:-$(pick_device Booted)}
device=${device:-$(pick_device Shutdown)}

if [[ -z "$device" ]]; then
    echo "No available $pattern simulator. Create one in Xcode or set AKARU_SIMULATOR to a simulator UDID." >&2
    exit 1
fi

xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" -b >/dev/null
open -a Simulator --args -CurrentDeviceUDID "$device" 2>/dev/null || true

scripts/apple/build-akarukit.sh
xcodegen generate --spec apple/Akaru/project.yml --quiet
xcodebuild -project apple/Akaru/Akaru.xcodeproj -scheme Akaru -configuration Debug \
    -destination "platform=iOS Simulator,id=$device" -derivedDataPath "$derived" -quiet build

xcrun simctl install "$device" "$derived/Build/Products/Debug-iphonesimulator/Akaru.app"
if [[ "${AKARU_INSTALL_ONLY:-0}" == 1 ]]; then
    echo "Akaru is installed on simulator $device."
    exit 0
fi

xcrun simctl terminate "$device" "$bundle" 2>/dev/null || true
xcrun simctl launch "$device" "$bundle" "$@"

echo "Akaru is running on simulator $device."
