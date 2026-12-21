#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/../.."

export CARGO_TARGET_DIR=target/ios-app
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=line-tables-only
export IPHONEOS_DEPLOYMENT_TARGET=18.0
export CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS="${CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS:-} -C target-feature=+fp16"
export AKARU_MPV_LIB_DIR="${AKARU_MPV_LIB_DIR:-$(brew --prefix mpv)/lib}"

package="$PWD/apple/Packages/AkaruKit"
output="$PWD/$CARGO_TARGET_DIR"
generated="$output/bindings"
device="$output/aarch64-apple-ios/debug/libakaru_ffi.a"
simulator="$output/aarch64-apple-ios-sim/debug/libakaru_ffi.a"
framework="$package/AkaruKit.xcframework"

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    cargo rustc --locked -p akaru-ffi --lib --crate-type staticlib --target "$target"
done

if [[ ! -d "$framework" || "$device" -nt "$framework" || "$simulator" -nt "$framework" || ! -f "$package/Sources/AkaruKit/akaru_ffi.swift" || crates/akaru-ffi/examples/swift_bindings.rs -nt "$framework" || "$0" -nt "$framework" ]]; then
    mkdir -p "$generated" "$package/Sources/AkaruKit"
    cargo run --locked -p akaru-ffi --example swift_bindings -- "$simulator" "$generated"
    mv "$generated/akaru_ffi.swift" "$package/Sources/AkaruKit/"
    rm -rf "$framework"
    xcodebuild -create-xcframework \
        -library "$device" -headers "$generated" \
        -library "$simulator" -headers "$generated" \
        -output "$framework"
fi
