#!/usr/bin/env bash
set -euo pipefail

if (( $# != 2 )); then
    printf 'Usage: %s OUTPUT.apk LIBMPV_DIRECTORY\n' "$0" >&2
    exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p -- "$(dirname -- "$1")"
apk="$(cd -- "$(dirname -- "$1")" && pwd)/$(basename -- "$1")"
libmpv="$(cd -- "$2" && pwd)"
test -f "$libmpv/libmpv.so"

: "${ANDROID_HOME:?ANDROID_HOME has to name the folder of the Android SDK}"
: "${ANDROID_NDK_HOME:?ANDROID_NDK_HOME has to name the folder of the Android NDK}"

oldest=28
newest=35
described_by=36
profile="${AKARU_PROFILE:-release}"
target="${AKARU_TARGET:-aarch64-linux-android}"
features="${AKARU_FEATURES:-}"

case "$target" in
    aarch64-linux-android) abi=arm64-v8a ;;
    x86_64-linux-android) abi=x86_64 ;;
    *) printf 'Unknown target: %s\n' "$target" >&2; exit 2 ;;
esac

case "$profile" in
    dev | emulator) java_build=--debug ;;
    *) java_build=--release ;;
esac

first() {
    local found=("$@")
    printf '%s\n' "${found[0]}"
}

platform="$ANDROID_HOME/platforms/android-$newest/android.jar"
description="$ANDROID_HOME/platforms/android-$described_by/android.jar"
tools="$(printf '%s\n' "$ANDROID_HOME"/build-tools/* | sort -V | tail -n 1)"
clang="$(first "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin)"
name="${target//-/_}"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)"

for needed in "$platform" "$description"; do
    if [[ ! -f "$needed" ]]; then
        printf 'Missing: %s\nInstall it with: sdkmanager "platforms;%s"\n' \
            "$needed" "$(basename -- "$(dirname -- "$needed")")" >&2
        exit 2
    fi
done
test -x "$tools/aapt2"
test -x "$clang/$target$oldest-clang"

export "CC_$name=$clang/$target$oldest-clang"
export "CXX_$name=$clang/$target$oldest-clang++"
export "AR_$name=$clang/llvm-ar"
export "CARGO_TARGET_$(tr a-z A-Z <<< "$name")_LINKER=$clang/$target$oldest-clang"
export ANDROID_PLATFORM="android-$newest"
export AKARU_MPV_LIB_DIR="$libmpv"
export CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"

cd -- "$root"
cargo build --locked -p akaru-android --target "$target" --profile "$profile" \
    --features "$features"

packages="$(cargo metadata --locked --format-version 1)"

java_of() {
    local manifest
    manifest="$(grep -o "\"[^\"]*/$1-[^\"/]*/Cargo.toml\"" <<< "$packages" | sort -u | tr -d '"')"
    local java="${manifest%/Cargo.toml}/java"
    if [[ ! -d "$java" ]]; then
        printf 'No Java of %s: %s\n' "$1" "$java" >&2
        return 1
    fi
    printf '%s\n' "$java"
}

reader="$(java_of accesskit_android)"
slint="$(java_of i-slint-backend-android-activity)"

work="$(mktemp -d "$(dirname -- "$apk")/.apk.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/apk/lib/$abi" "$work/classes" "$work/names" "$work/slint"

cp -- "$slint/SlintAndroidJavaHelper.java" "$work/slint/"
if ! patch -F 0 -d "$work/slint" -p1 < packaging/android/slint-typing.patch; then
    printf 'packaging/android/slint-typing.patch does not fit %s: Slint has changed. See part 8 of docs/akaru-next.\n' \
        "$slint" >&2
    exit 1
fi

"$tools/aapt2" compile --dir packaging/android/res -o "$work/res.zip"
"$tools/aapt2" link -o "$work/unaligned.apk" -I "$description" \
    --manifest packaging/android/AndroidManifest.xml --java "$work/names" \
    --min-sdk-version "$oldest" --target-sdk-version "$newest" \
    --version-code "${AKARU_VERSION_CODE:-1}" --version-name "$version" "$work/res.zip"

mapfile -d '' -t sources < <(find packaging/android/java "$reader" "$work/slint" "$work/names" -name '*.java' -print0)
javac --release 17 -encoding UTF-8 -Xlint:all,-options -classpath "$platform" -d "$work/classes" "${sources[@]}"

mapfile -d '' -t classes < <(find "$work/classes" -name '*.class' -print0)
"$tools/d8" "$java_build" --lib "$platform" --min-api "$oldest" \
    --output "$work/apk" "${classes[@]}"

install -m 644 "$CARGO_TARGET_DIR/$target/${profile/#dev/debug}/libakaru.so" "$libmpv"/*.so "$work/apk/lib/$abi/"
shared="$clang/../sysroot/usr/lib/$target/libc++_shared.so"
[[ -f "$work/apk/lib/$abi/libc++_shared.so" ]] || install -m 644 "$shared" "$work/apk/lib/$abi/"
"$clang/llvm-strip" --strip-unneeded "$work/apk/lib/$abi/"*.so
(cd -- "$work/apk" && zip -q -0 -r "$work/unaligned.apk" classes.dex lib)

"$tools/zipalign" -f -P 16 4 "$work/unaligned.apk" "$work/aligned.apk"

keystore="${AKARU_KEYSTORE:-$CARGO_TARGET_DIR/akaru-debug.keystore}"
password="${AKARU_KEYSTORE_PASSWORD:-android}"
if [[ ! -f "$keystore" ]]; then
    keytool -genkeypair -keystore "$keystore" -storepass "$password" -keypass "$password" \
        -alias akaru -keyalg RSA -keysize 3072 -validity 10000 -dname "CN=Akaru debug"
fi
"$tools/apksigner" sign --ks "$keystore" --ks-pass "pass:$password" --out "$apk" "$work/aligned.apk"
"$tools/apksigner" verify "$apk"
printf 'Wrote %s\n' "$apk"
