#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/../.."

device=${AKARU_SIMULATOR:-$(xcrun simctl list devices booted | awk -F '[()]' '/iPhone/ && !found {print $2; found=1}')}
derived="$PWD/target/ios-app/DerivedData"

if [[ -z "$device" ]]; then
    echo "Boot an iPhone simulator or set AKARU_SIMULATOR to a booted simulator UDID." >&2
    exit 1
fi

scripts/apple/build-akarukit.sh
xcodegen generate --spec apple/Akaru/project.yml
xcodebuild -project apple/Akaru/Akaru.xcodeproj -scheme Akaru -configuration Debug \
    -destination "platform=iOS Simulator,id=$device" -derivedDataPath "$derived" build
xcrun simctl install "$device" "$derived/Build/Products/Debug-iphonesimulator/Akaru.app"

if [[ -n "${AGENT_DEVICE:-}" ]]; then
    "$AGENT_DEVICE" open app.akaru.ios --relaunch "$@"
else
    npx --yes agent-device open app.akaru.ios --platform ios --udid "$device" --relaunch "$@"
fi
