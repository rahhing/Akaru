#!/usr/bin/env bash
# Sourced by the AppImage builder. ELF version needs are not a full compatibility test.
check_glibc() {
    local maximum="$1" elf="$2" versions needed newest
    if ! versions="$(LC_ALL=C readelf --version-info -- "$elf")"; then
        printf 'Cannot check ELF requirements for %s\n' "$elf" >&2
        return 2
    fi
    needed="$(printf '%s\n' "$versions" | awk '
        /^Version needs section/ { needs=1; next }
        /^Version .*section/ { needs=0 }
        needs {
            for (i=1; i<=NF; i++) {
                if ($i ~ /^GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?$/) {
                    sub(/^GLIBC_/, "", $i)
                    print $i
                }
            }
        }
    ' | LC_ALL=C sort -V | tail -n 1)"
    if [[ -z "$needed" ]]; then
        return 0
    fi
    newest="$(printf '%s\n%s\n' "$maximum" "$needed" | LC_ALL=C sort -V | tail -n 1)"
    if [[ "$newest" != "$maximum" ]]; then
        printf '%s requires glibc %s, above the selected baseline %s. Rebuild on the baseline.\n' \
            "$elf" "$needed" "$maximum" >&2
        return 1
    fi
}
