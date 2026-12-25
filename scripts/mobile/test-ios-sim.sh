#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
source scripts/mobile/ios-sim.sh

choose_device
pictures="${AKARU_PICTURES:-$phone/pictures/$device}"
results="$phone/results/$device.xcresult"
chosen=()
for test in "$@"; do
    chosen+=("-only-testing:AkaruPhoneTests/$test")
done

if [[ "${AKARU_BUILT:-0}" != 1 ]]; then
    build_app build-for-testing
fi
if [[ "$staged" == 1 ]]; then
    open_stage
    export TEST_RUNNER_AKARU_STAGE="$stage" TEST_RUNNER_AKARU_PROPS="${AKARU_PROPS:-}"
fi
start_device
if [[ "${AKARU_FRESH:-0}" == 1 ]]; then
    xcrun simctl uninstall "$device" "$bundle"
fi
xcrun simctl spawn "$device" defaults write com.apple.keyboard.preferences \
    AutomaticMinimizationEnabled -bool NO
mkdir -p -- "$pictures" "$phone/results"
rm -rf -- "$results"

TEST_RUNNER_AKARU_PICTURES="$pictures" TEST_RUNNER_AKARU_SIDEWAYS="${AKARU_SIDEWAYS:-0}" \
    xcodebuild test-without-building \
    -project apple/Phone/AkaruPhone.xcodeproj -scheme AkaruPhone -configuration Debug \
    -destination "$destination" -derivedDataPath "$phone/DerivedData" \
    -resultBundlePath "$results" -parallel-testing-enabled NO -quiet \
    ${chosen[@]+"${chosen[@]}"}

echo "The pictures are in $pictures."
