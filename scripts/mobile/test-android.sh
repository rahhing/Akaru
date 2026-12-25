#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."

: "${ANDROID_HOME:?ANDROID_HOME has to name the folder of the Android SDK}"
: "${AKARU_APK:?AKARU_APK has to name an app of build-apk.sh with AKARU_FEATURES=stand-in}"

only_this_mac='(version 1)
(allow default)
(deny network-outbound (literal "/private/var/run/mDNSResponder"))
(deny network-outbound (remote tcp "*:*"))
(deny network-outbound (remote udp "*:53"))
(deny network-outbound (remote udp "*:123"))
(deny network-outbound (remote udp "*:443"))
(deny network-outbound (socket-protocol 1))
(deny network-outbound (socket-protocol 58))
(allow network-outbound (remote tcp "localhost:*"))'

is_a_mac() {
    [[ "$(uname)" == Darwin ]]
}

if [[ -z "${AKARU_INSIDE:-}" ]]; then
    export AKARU_INSIDE=1

    if is_a_mac; then
        exec sandbox-exec -p "$only_this_mac" "$BASH" "$0" "$@"
    fi
    exec unshare --user --net --map-current-user --keep-caps "$BASH" "$0" "$@"
fi

port="${AKARU_EMULATOR_PORT:-5600}"
device="${AKARU_EMULATOR:?AKARU_EMULATOR has to name a virtual device}"
stage_port="${AKARU_STAGE_PORT:-4700}"
output="${CARGO_TARGET_DIR:-$PWD/target}/android-tests"

export ANDROID_SERIAL="emulator-$port"
export ANDROID_ADB_SERVER_PORT="$((port + 10000))"
export AKARU_PICTURES="${AKARU_PICTURES:-$output/pictures}"
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
export PYTHONDONTWRITEBYTECODE=1

mkdir -p -- "$output" "$AKARU_PICTURES"
unset DISPLAY WAYLAND_DISPLAY

close_off() {
    is_a_mac && return

    ip link set lo up
    ip link add name inside type dummy
    ip address add 192.0.2.1/32 dev inside
    ip address add fd00::1/128 dev inside nodad
    ip link set inside up
}

leave() {
    adb emu kill >/dev/null 2>&1 || true
    adb kill-server >/dev/null 2>&1 || true
    [[ -z "${services:-}" ]] || kill "$services" 2>/dev/null || true
    [[ -z "${emulator:-}" ]] || wait "$emulator" 2>/dev/null || true
}

start_device() {
    emulator -avd "$device" -port "$port" -no-window -no-audio -no-boot-anim -no-metrics \
        -no-snapshot -memory 3072 -gpu "${AKARU_GPU:-swiftshader}" \
        > "$output/emulator.log" 2>&1 &
    emulator=$!
    is_a_mac || echo 700 > "/proc/$emulator/oom_score_adj"

    wait_for_a_start_after none
    leave_out_the_lock_screen
    adb shell settings put secure immersive_mode_confirmations confirmed
    renew_the_words
    renew_the_voices
}

leave_out_the_lock_screen() {
    [[ "$(adb shell locksettings get-disabled)" != true ]] || return 0

    local before
    before="$(this_start)"

    adb shell "locksettings set-disabled true; sync"
    adb reboot
    wait_for_a_start_after "$before"
}

wait_for_a_start_after() {
    local before="$1"

    until [[ "$(this_start)" != "$before" && "$(adb shell getprop sys.boot_completed 2>/dev/null)" == 1 ]]; do
        kill -0 "$emulator" 2>/dev/null || { tail "$output/emulator.log" >&2; exit 1; }
        sleep 0.5
    done
}

this_start() {
    adb shell cat /proc/sys/kernel/random/boot_id 2>/dev/null
}

renew_the_words() {
    renew com.google.android.inputmethod.latin android.settings.APP_SEARCH_SETTINGS \
        "dumpsys input_method | grep mInputShown=true"
}

renew_the_voices() {
    renew com.google.android.tts com.android.settings.TTS_SETTINGS "pidof com.google.android.tts"
}

renew() {
    local app="$1" page="$2" ready="$3"

    adb shell "pm path $app" >/dev/null || return 0
    adb shell "pm clear $app; am start -W -a $page" >/dev/null

    for _ in {1..40}; do
        adb shell "$ready" >/dev/null && break
        sleep 0.5
    done

    sleep 5
    adb shell "sync; input keyevent HOME"
}

open_stage() {
    [[ -n "${AKARU_STAGE_PROGRAM:-}" ]] || return 0

    local address="127.0.0.1:$stage_port"
    local folders=()

    [[ -z "${AKARU_PROPS:-}" ]] || folders+=(--props "$AKARU_PROPS")
    [[ -z "${AKARU_VOICES:-}" ]] || folders+=(--voices "$AKARU_VOICES")
    "$AKARU_STAGE_PROGRAM" --listen "$address" ${folders[@]+"${folders[@]}"} > "$output/stage.log" 2>&1 &
    services=$!
    export AKARU_STAGE="http://$address"

    until curl --fail --silent --output /dev/null "$AKARU_STAGE/stage/heard/strangers"; do
        kill -0 "$services" 2>/dev/null || { tail "$output/stage.log" >&2; exit 1; }
        sleep 0.2
    done
    adb reverse "tcp:$stage_port" "tcp:$stage_port" >/dev/null
}

trap leave EXIT
close_off
scripts/mobile/android/build-finger.sh "$output/finger.apk"
start_device
open_stage
for app in app.akaru.finger app.akaru.mobile; do
    adb uninstall "$app" >/dev/null 2>&1 || true
done
adb install -g "$output/finger.apk" >/dev/null
adb install -g "$AKARU_APK" >/dev/null

if (( $# == 0 )); then
    set -- places_test pages_test typing_test flows_test player_test film_test services_test reminders_test links_test motor_test small_window_test background_test
fi
PYTHONPATH=scripts/mobile/android python3 -m unittest -v "$@"
printf 'The pictures are in %s\n' "$AKARU_PICTURES"
