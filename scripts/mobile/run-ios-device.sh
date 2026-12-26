#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
source scripts/mobile/ios.sh

target=aarch64-apple-ios
destination="generic/platform=iOS"
app="$products/Debug-iphoneos/Akaru.app"

connected_device() {
    xcrun devicectl list devices --hide-default-columns --hide-headers --columns Identifier \
        --filter "State BEGINSWITH 'connected' AND hardwareProperties.reality = 'physical'" \
        2>/dev/null | awk 'NF { print $1; exit }'
}

if [[ -z "${AKARU_TEAM:-}" ]]; then
    build_app build CODE_SIGNING_ALLOWED=NO
    echo "Akaru is built for a real device, without a signature: $app"
    echo "Set AKARU_TEAM to sign it, install it on a connected device and start it."
    exit 0
fi

device="${AKARU_DEVICE:-$(connected_device)}"
[[ -n "$device" ]] || { echo "No iPhone or iPad is connected. AKARU_DEVICE can name one." >&2; exit 1; }

build_app build -allowProvisioningUpdates DEVELOPMENT_TEAM="$AKARU_TEAM" \
    CODE_SIGN_STYLE=Automatic
xcrun devicectl device install app --device "$device" "$app"
xcrun devicectl device process launch --terminate-existing --device "$device" "$bundle" "$@"
