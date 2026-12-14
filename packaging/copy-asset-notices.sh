#!/usr/bin/env bash
# Stage the notices for assets tracked in this checkout, not for external runtimes.
set -euo pipefail
if (( $# != 1 )); then
    printf 'Usage: %s DESTINATION\n' "$0" >&2
    exit 2
fi
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
destination="$1"
shopt -s nullglob
sources=("$root/assets/licenses/"*.txt)
(( ${#sources[@]} > 0 ))
mkdir -p -- "$destination"
for notice in "${sources[@]}"; do
    install -m 644 "$notice" "$destination/"
done
