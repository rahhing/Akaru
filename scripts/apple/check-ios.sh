#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"

if [[ "$(uname -s)" == Darwin ]]; then
    export IPHONEOS_DEPLOYMENT_TARGET=18.0
    export CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS="${CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS:-} -C target-feature=+fp16"
else
    stubs="$(mktemp -d "${TMPDIR:-/tmp}/akaru-ios-stubs.XXXXXXXX")"
    trap 'rm -rf -- "$stubs"' EXIT

    cat > "$stubs/cc" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
out=""
next_is_out=0
for arg in "$@"; do
    if [[ "$next_is_out" -eq 1 ]]; then
        out="$arg"
        next_is_out=0
        continue
    fi
    case "$arg" in
        -o) next_is_out=1 ;;
        -o*) out="${arg#-o}" ;;
    esac
done
if [[ -n "$out" ]]; then
    mkdir -p -- "$(dirname -- "$out")"
    : > "$out"
fi
EOF

    cat > "$stubs/ar" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
for arg in "$@"; do
    case "$arg" in
        *.a)
            mkdir -p -- "$(dirname -- "$arg")"
            printf '!<arch>\n' > "$arg"
            break
            ;;
    esac
done
EOF

    chmod +x "$stubs/cc" "$stubs/ar"

    export CC_aarch64_apple_ios="$stubs/cc"
    export AR_aarch64_apple_ios="$stubs/ar"
    export CC_aarch64_apple_ios_sim="$stubs/cc"
    export AR_aarch64_apple_ios_sim="$stubs/ar"
    export SDKROOT="${SDKROOT:-$stubs}"
fi

cd -- "$root"
cargo clippy --locked -p akaru-ffi --all-targets --target aarch64-apple-ios -- -D warnings
cargo clippy --locked -p akaru-ffi --all-targets --target aarch64-apple-ios-sim -- -D warnings
