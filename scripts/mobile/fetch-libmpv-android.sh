#!/usr/bin/env bash
set -euo pipefail

folder="${1:?Give the folder that will hold libmpv.}"
version=1.1.0
checksum=20fd972e70d8e73bf8900d911f3ae0eeae354606baeb0fe58caa1a6380e196aa
archive="libmpv-$version.aar"
address="https://repo1.maven.org/maven2/dev/jdtech/mpv/libmpv/$version/$archive"

mkdir -p -- "$folder"
folder="$(cd -- "$folder" && pwd)"
work="$(mktemp -d "$folder/.libmpv.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT

curl --fail --location --silent --show-error --output "$work/$archive" "$address"
printf '%s  %s\n' "$checksum" "$work/$archive" | sha256sum --check --quiet

for abi in arm64-v8a x86_64; do
    unzip -q "$work/$archive" "jni/$abi/*" -x '*/libplayer.so' -d "$work"
    rm -rf -- "${folder:?}/$abi"
    mv -- "$work/jni/$abi" "$folder/$abi"
done
printf 'libmpv is in %s\n' "$folder"
