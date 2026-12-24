#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
source scripts/mobile/ios-sim.sh

choose_device
build_app build
start_device
xcrun simctl install "$device" "$products/Debug-iphonesimulator/Akaru.app"

if [[ "${AKARU_INSTALL_ONLY:-0}" == 1 ]]; then
    echo "Akaru is installed on simulator $device."
    exit 0
fi

if [[ "$staged" == 1 ]]; then
    open_stage
    set -- --stage "$stage" "$@"
fi
xcrun simctl terminate "$device" "$bundle" 2>/dev/null || true
xcrun simctl launch "$device" "$bundle" "$@"

if [[ "$staged" == 1 ]]; then
    echo "The made-up services answer until you press Ctrl-C."
    wait "$services"
fi
