#!/usr/bin/env bash
set -euo pipefail

if (( $# < 1 )); then
    printf 'Usage: %s EMPTY_PACKAGE_WORK_DIRECTORY [makepkg arguments]\n' "$0" >&2
    exit 2
fi
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p -- "$1"
out="$(cd -- "$1" && pwd)"
shift
if [[ -n "$(find "$out" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
    printf 'Refusing to overwrite files in %s\n' "$out" >&2
    exit 2
fi

rev="$(git -C "$root" rev-parse --verify HEAD)"
version="$(git -C "$root" show "$rev:Cargo.toml" |
    sed -n 's/^version = "\([0-9][0-9A-Za-z.+-]*\)"$/\1/p' | head -n 1)"
if [[ -z "$version" ]]; then
    printf 'Could not determine Akaru’s version at %s\n' "$rev" >&2
    exit 2
fi
# Arch pkgver values cannot contain hyphens; retain the exact source ID separately.
version="${version//-/.}"
git -C "$root" archive --format=tar.gz --prefix=akaru-source/ "$rev" > "$out/akaru-source.tar.gz"
printf '%s\n' "$rev" > "$out/AKARU_SOURCE_REVISION"
hash="$(sha256sum "$out/akaru-source.tar.gz" | cut -d ' ' -f1)"
revision_hash="$(sha256sum "$out/AKARU_SOURCE_REVISION" | cut -d ' ' -f1)"
# Use the recipe from the same commit, even in a checkout with local edits.
git -C "$root" show "$rev:packaging/linux/arch/PKGBUILD" |
    sed -e "s/^pkgver=.*/pkgver=$version/" -e "s/SOURCE_SHA256/$hash/" \
        -e "s/REVISION_SHA256/$revision_hash/" > "$out/PKGBUILD"

cd -- "$out"
exec makepkg "$@"
