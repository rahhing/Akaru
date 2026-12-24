source scripts/mobile/ios.sh

target=aarch64-apple-ios-sim
staged="${AKARU_STAGE:-0}"
stage="http://127.0.0.1:${AKARU_STAGE_PORT:-4700}"

if [[ "$staged" == 1 ]]; then
    features="$features stand-in"
fi

pick_device() {
    xcrun simctl list devices available | awk -v kind="$1" -v state="$2" -F '[()]' \
        '$0 ~ kind && $0 ~ state && !found { print $(NF-3); found = 1 }'
}

choose_device() {
    local pattern

    case "${AKARU_DEVICE:-iphone}" in
        iphone) pattern="iPhone" ;;
        ipad) pattern="iPad" ;;
        *) echo "AKARU_DEVICE must be iphone or ipad." >&2; exit 1 ;;
    esac

    device="${AKARU_SIMULATOR:-$(pick_device "$pattern" Booted)}"
    device="${device:-$(pick_device "$pattern" Shutdown)}"
    [[ -n "$device" ]] || { echo "No $pattern simulator. Create one in Xcode." >&2; exit 1; }
    destination="platform=iOS Simulator,id=$device"
}

start_device() {
    xcrun simctl boot "$device" 2>/dev/null || true
    xcrun simctl bootstatus "$device" -b >/dev/null
}

stage_answers() {
    curl --fail --silent --output /dev/null "$stage/stage/heard/strangers"
}

open_stage() {
    local folders=()

    need cargo curl
    if stage_answers; then
        echo "Something answers at $stage already." >&2
        exit 1
    fi
    if [[ -n "${AKARU_PROPS:-}" ]]; then
        folders+=(--props "$AKARU_PROPS")
    fi
    if [[ -n "${AKARU_VOICES:-}" ]]; then
        folders+=(--voices "$AKARU_VOICES")
    fi

    AKARU_MPV_LIB_DIR="${AKARU_MPV_LIB_DIR:-$(brew --prefix mpv)/lib}" \
        CARGO_TARGET_DIR="$PWD/target" env -u IPHONEOS_DEPLOYMENT_TARGET \
        cargo build --locked -p akaru-stage --features link
    target/debug/akaru-stage --listen "${stage#http://}" ${folders[@]+"${folders[@]}"} &
    services=$!
    trap 'kill "$services" 2>/dev/null || true' EXIT

    until stage_answers; do
        kill -0 "$services" 2>/dev/null || { echo "The made-up services ended." >&2; exit 1; }
        sleep 0.2
    done
}
