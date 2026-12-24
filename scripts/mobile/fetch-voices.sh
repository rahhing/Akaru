#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."

folder="${1:?Give the folder that will hold the voices.}"
catalog=crates/akaru-tts/src/catalog.rs
assets=crates/akaru-tts/src/kokoro/assets.rs

field() {
    sed -n "/ModelId::Kokoro82m,\$/,/},/s/.*$1: \"\(.*\)\",/\1/p" "$catalog" | head -n 1
}

fetch() {
    local target="$folder/$1"

    [[ -s "$target" ]] && return
    mkdir -p -- "$(dirname -- "$target")"
    curl --fail --location --silent --show-error --output "$target.part" "https://$1"
    mv -- "$target.part" "$target"
}

model="huggingface.co/$(field repository)/resolve/$(field revision)"
dictionaries="raw.githubusercontent.com/hexgrad/misaki/$(sed -n 's/.*MISAKI_REVISION.*"\(.*\)";/\1/p' "$assets")"

fetch "$model/config.json"
fetch "$model/$(sed -n 's/.*WEIGHTS: &str = "\(.*\)";/\1/p' "$assets")"

grep -o '"misaki/data/[a-z_]*\.json"' "$assets" | tr -d '"' | while read -r file; do
    fetch "$dictionaries/$file"
done
grep -oE '^    \("[ab][fm]_[a-z]+"' "$assets" | tr -d ' ("' | while read -r voice; do
    fetch "$model/voices/$voice.pt"
done
