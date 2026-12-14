#!/usr/bin/env bash
# Run Rust tests without opening a desktop window or reading a user profile.
set -euo pipefail

isolate_network=0
if [[ "${1:-}" == --isolate-network ]]; then
    isolate_network=1
    shift
fi
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
profile="$(mktemp -d "${TMPDIR:-/tmp}/akaru-test-profile.XXXXXXXX")"
trap 'rm -rf -- "$profile"' EXIT
install -d -m 700 "$profile"/{config,data,cache,state,runtime}

unset DISPLAY WAYLAND_DISPLAY KDE_FULL_SESSION
export XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data"
export XDG_CACHE_HOME="$profile/cache" XDG_STATE_HOME="$profile/state"
export XDG_RUNTIME_DIR="$profile/runtime"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$profile/no-session"
export PULSE_SERVER="unix:$profile/no-audio"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0

cd -- "$root"
if (( isolate_network )); then
    # Leave only loopback for HTTP/provider fixtures; never change host networking.
    unshare --user --map-root-user --net -- bash -c '
        set -eu
        ip link set lo up
        exec "$@"
    ' _ cargo test --locked "$@"
else
    cargo test --locked "$@"
fi
