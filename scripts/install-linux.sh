#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
prefix="${AKARU_PREFIX:-$HOME/.local}"
bin_dir="$prefix/bin"
apps_dir="$prefix/share/applications"
icons_dir="$prefix/share/icons/hicolor"

profile_flags=(--release)
target_dir="${CARGO_TARGET_DIR:-$root/target}"
if [[ "${AKARU_FAST:-0}" == "1" ]]; then
    export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
    target_dir="${CARGO_TARGET_DIR:-$root/target/agents/slint}"
fi

if [[ "${AKARU_SKIP_BUILD:-0}" != "1" ]]; then
    (cd "$root" && CARGO_TARGET_DIR="$target_dir" cargo build --locked "${profile_flags[@]}" -p akaru-slint)
fi

mkdir -p "$bin_dir" "$apps_dir"
# Keep link symbols in Cargo's build output for diagnostics, not the installed copy.
strip_flags=()
if [[ "${AKARU_KEEP_SYMBOLS:-0}" != "1" ]]; then
    strip_flags=(-s)
fi
install "${strip_flags[@]}" -m 755 "$target_dir/release/akaru-slint" "$bin_dir/.akaru-slint.new"
mv -f "$bin_dir/.akaru-slint.new" "$bin_dir/akaru-slint"

for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "$icons_dir/${size}x${size}/apps"
    rsvg-convert -w "$size" -h "$size" "$root/assets/akaru.svg" -o "$icons_dir/${size}x${size}/apps/akaru.png"
done
mkdir -p "$icons_dir/scalable/apps"
install -m 644 "$root/assets/akaru.svg" "$icons_dir/scalable/apps/akaru.svg"

{
    sed "s|^Exec=.*|Exec=$bin_dir/akaru-slint %u|" "$root/assets/akaru.desktop"
} > "$apps_dir/akaru.desktop.new"
mv -f "$apps_dir/akaru.desktop.new" "$apps_dir/akaru.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database "$apps_dir" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$icons_dir" || true
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 --noincremental >/dev/null 2>&1 || true

echo "Installed Akaru to $bin_dir/akaru-slint"
