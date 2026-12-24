#!/usr/bin/env bash
set -euo pipefail

mkdir -p -- "$(dirname -- "${1:?Give the file for the test driver.}")"
apk="$(cd -- "$(dirname -- "$1")" && pwd)/$(basename -- "$1")"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/finger"

platform="$(printf '%s\n' "$ANDROID_HOME"/platforms/android-*/android.jar | sort -V | tail -n 1)"
tools="$(printf '%s\n' "$ANDROID_HOME"/build-tools/* | sort -V | tail -n 1)"
work="$(mktemp -d "$(dirname -- "$apk")/.finger.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/classes"

mapfile -d '' -t sources < <(find . -name '*.java' -print0)
javac --release 17 -encoding UTF-8 -classpath "$platform" -d "$work/classes" "${sources[@]}"
mapfile -d '' -t classes < <(find "$work/classes" -name '*.class' -print0)
"$tools/d8" --debug --lib "$platform" --min-api 28 --output "$work" "${classes[@]}"

"$tools/aapt2" link -o "$work/finger.apk" -I "$platform" --manifest AndroidManifest.xml \
    --min-sdk-version 28 --target-sdk-version 35
(cd -- "$work" && zip -q finger.apk classes.dex)
"$tools/zipalign" -f 4 "$work/finger.apk" "$work/aligned.apk"

keytool -genkeypair -keystore "$work/key" -storepass android -keypass android -alias finger \
    -keyalg RSA -keysize 2048 -validity 100 -dname "CN=Finger" 2>/dev/null
"$tools/apksigner" sign --ks "$work/key" --ks-pass pass:android --out "$apk" "$work/aligned.apk"
