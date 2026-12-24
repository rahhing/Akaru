#!/usr/bin/env bash
set -euo pipefail

if (( $# != 2 )); then
    printf 'Usage: %s LOCAL_ARCH_PACKAGE EXPECTED_GIT_REVISION\n' "$0" >&2
    exit 2
fi
package="$(realpath -e -- "$1")"
revision="$2"
if [[ ! "$revision" =~ ^[0-9a-f]{40}$ ]]; then
    printf 'Provide the full source commit from AKARU_SOURCE_REVISION.\n' >&2
    exit 2
fi
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

bsdtar -xOf "$package" .PKGINFO > "$work/package-info"
grep -Fxq 'pkgname = akaru' "$work/package-info"
grep -Fxq 'arch = x86_64' "$work/package-info"
if [[ "$(bsdtar -xOf "$package" usr/share/doc/akaru/SOURCE_REVISION)" != "$revision" ]]; then
    printf 'Package source does not match the requested commit.\n' >&2
    exit 1
fi
bsdtar -xOf "$package" usr/bin/akaru-slint > "$work/akaru-slint"
readelf -h "$work/akaru-slint" | grep -Eq 'Machine:.*X86-64'
bsdtar -xOf "$package" usr/lib/akaru/akaru-ytdlp > "$work/akaru-ytdlp"
readelf -h "$work/akaru-ytdlp" | grep -Eq 'Machine:.*X86-64'
grep -Eq '^optdepend = deno: ' "$work/package-info"
grep -Eq '^optdepend = ffmpeg: ' "$work/package-info"
bsdtar -xOf "$package" usr/share/applications/akaru.desktop > "$work/akaru.desktop"
desktop-file-validate "$work/akaru.desktop"
grep -Fxq 'Exec=akaru-slint %u' "$work/akaru.desktop"
test -n "$(bsdtar -xOf "$package" usr/share/licenses/akaru/LICENSE)"
test -n "$(bsdtar -xOf "$package" usr/share/licenses/akaru/third-party/yt-dlp-rs-Unlicense.txt)"
bsdtar -tf "$package" > "$work/members"
grep -Eq '^usr/share/licenses/akaru/third-party/[^/]+\.txt$' "$work/members"

printf 'Akaru source: %s\n' "$revision"
printf 'Package bytes: %s\n' "$(stat -c '%s' "$package")"
printf 'Executable bytes: %s\n' "$(stat -c '%s' "$work/akaru-slint")"
printf 'Helper bytes: %s\n' "$(stat -c '%s' "$work/akaru-ytdlp")"
sha256sum "$package"
