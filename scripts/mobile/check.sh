#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
stubs="$(mktemp -d "${TMPDIR:-/tmp}/akaru-mobile-stubs.XXXXXXXX")"
trap 'rm -rf -- "$stubs"' EXIT

mkdir -p "$stubs"/{bin,java/bin,sdk/platforms/android-35,sdk/build-tools/35.0.0}

cat > "$stubs/bin/cc" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
out=""
next=0
for argument in "$@"; do
    if (( next )); then
        out="$argument"
        next=0
        continue
    fi
    case "$argument" in
        -o) next=1 ;;
        -o*) out="${argument#-o}" ;;
    esac
done
if [[ -n "$out" ]]; then
    mkdir -p -- "$(dirname -- "$out")"
    : > "$out"
fi
STUB

cat > "$stubs/bin/ar" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
for argument in "$@"; do
    if [[ "$argument" == *.a ]]; then
        mkdir -p -- "$(dirname -- "$argument")"
        printf '!<arch>\n' > "$argument"
        break
    fi
done
STUB

cat > "$stubs/java/bin/javac" <<'STUB'
#!/usr/bin/env bash
[[ "${1:-}" == -version || "${1:-}" == --version ]] && echo "javac 17.0.0"
exit 0
STUB

cat > "$stubs/java/bin/java" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
out=""
next=0
for argument in "$@"; do
    if (( next )); then
        out="$argument"
        next=0
    fi
    [[ "$argument" == --output ]] && next=1
done
if [[ -n "$out" ]]; then
    : > "$out/classes.dex"
fi
STUB

chmod +x "$stubs"/bin/* "$stubs"/java/bin/*
printf 'JAVA_VERSION="17.0.0"\n' > "$stubs/java/release"
: > "$stubs/sdk/platforms/android-35/android.jar"
mkdir -p "$stubs/sdk/build-tools/35.0.0/lib"
: > "$stubs/sdk/build-tools/35.0.0/lib/d8.jar"

check() {
    local target="$1" package="$2" name="${1//-/_}"

    export "CC_$name=$stubs/bin/cc" "CXX_$name=$stubs/bin/cc" "AR_$name=$stubs/bin/ar"
    cargo clippy --locked -p "$package" --target "$target" -- -D warnings
    cargo clippy --locked -p "$package" --target "$target" --features stand-in -- -D warnings
}

cd -- "$root"

for system in "${@:-ios android}"; do
    for part in $system; do
        case "$part" in
            ios) SDKROOT="${SDKROOT:-$stubs}" check aarch64-apple-ios akaru-slint ;;
            android)
                JAVA_HOME="$stubs/java" ANDROID_HOME="$stubs/sdk" ANDROID_NDK_HOME="$stubs" \
                    ANDROID_PLATFORM=android-35 check aarch64-linux-android akaru-android
                ;;
            *)
                echo "unknown system: $part" >&2
                exit 2
                ;;
        esac
    done
done
