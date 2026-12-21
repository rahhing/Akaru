# iOS build and FFI verification

`crates/akaru-ffi` builds for `aarch64-apple-ios` and `aarch64-apple-ios-sim` so the SwiftUI
frontend can link it as a static library via UniFFI 0.33 alongside MPVKit. Because this
workspace develops primarily on Linux without an Apple SDK, cross-target verification uses
stub C tools (`cc` and `ar`) to run `cargo clippy` without linking an Apple binary.

## What is gated on iOS and why

| Area | Crate(s) | Gating / behavior on `target_os = "ios"` | Reason |
|---|---|---|---|
| Keyring | `akaru-secrets`, `akaru-app` | `keyring` and `DesktopSecretStore` are gated to `linux`, `windows`, and `macos`. `akaru-ffi` routes `SecretStore` through the foreign `PlatformServices` trait. | iOS secrets live in Keychain Services managed by the Swift host app with its app access group. |
| libmpv linking | `akaru-player` | `libmpv2-sys` is a `cfg(not(target_os = "ios"))` dependency so Cargo never runs `libmpv2-sys`'s `build.rs` or emits `cargo:rustc-link-lib=mpv`. `crates/akaru-player/src/mpv/sys.rs` declares the C ABI types, constants, and `unsafe extern "C"` symbols directly. | On iOS, libmpv is supplied by MPVKit at final Xcode link time rather than via `-lmpv` during the Rust build. |
| Process spawning | `akaru-player` | `external::launch` and `contract::encode` gate `std::process::Command` to `cfg(not(target_os = "ios"))` and return `ExternalPlayerError::Unsupported` / `ClipError::Unsupported`. | iOS apps cannot spawn external desktop player processes or `ffmpeg`. |
| Built-in BitTorrent engine | `akaru-torrent`, `akaru-downloads`, `akaru-app` | `librqbit` and `rustls-rustcrypto` are gated to `cfg(not(target_os = "ios"))`. `librqbit-core` (`Id20`, `Magnet`, `magnet_from_torrent`), Debrid providers, and remote torrent clients (`qBittorrent`, `Transmission`) remain enabled. Built-in torrent playback and downloads return `TorrentError::PlatformUnsupported`, `DownloadErrorClass::PlatformUnsupported`, or `Failure::ClientConfiguration`. | `librqbit-dualstack-sockets` 0.7.0 fails to compile for iOS because `src/bind_device.rs` calls Linux `socket2::Socket::bind_device` outside `macos`/`windows` instead of Apple's `IP_BOUND_IF` helpers. |
| TTS hardware probing | `akaru-tts` | `crates/akaru-tts/src/hardware/platform.rs` gates desktop CLI probing (`sysctl`, `vm_stat`, `system_profiler`, `powershell.exe`) to `windows` and `macos`, and implements iOS detection in-process using `libc::sysctlbyname` (`hw.machine`, `hw.memsize`) and `os_proc_available_memory()`. | iOS cannot spawn helper binaries, while `sysctlbyname` and `os_proc_available_memory` are available in `libSystem`. |
| Desktop shell, MPRIS, Discord IPC, presenters | `akaru-slint`, `akaru-discord`, `akaru-present` | Not dependencies of `akaru-app` or `akaru-ffi`. | Desktop-only UI and IPC crates stay outside the FFI dependency graph. |

## Running the iOS check

Run from the workspace root:

```sh
scripts/apple/check-ios.sh
```

The script:

1. Creates temporary executable `cc` and `ar` stub scripts that write empty object files for
   `-o <path>` and minimal `!<arch>` headers for `*.a` archives, so C build scripts such as
   `ring` complete without an Apple toolchain.
2. Exports `CC_aarch64_apple_ios`, `AR_aarch64_apple_ios`, `CC_aarch64_apple_ios_sim`,
   `AR_aarch64_apple_ios_sim`, and `SDKROOT` (unless `SDKROOT` is already set). Setting
   `SDKROOT` prevents `cc-rs` from invoking `xcrun` when probing the iPhoneOS /
   iPhoneSimulator SDK paths on Linux.
3. Runs:
   - `cargo clippy --locked -p akaru-ffi --all-targets --target aarch64-apple-ios -- -D warnings`
   - `cargo clippy --locked -p akaru-ffi --all-targets --target aarch64-apple-ios-sim -- -D warnings`

Both `aarch64-apple-ios` and `aarch64-apple-ios-sim` must be installed via `rustup target add`.
The check verifies compilation, `cfg` gating, UniFFI macro scaffolding, and clippy lints, but
does not link a Mach-O binary.

## What the Swift side must provide

### Foreign traits

Currently exported by `akaru-ffi`:

- `PlatformServices`: implements `SecretStore` (`read_secret`, `write_secret`, `delete_secret`)
  against Keychain Services with the app's access group.
- `CollectionListener` (`on_batch`) and `PagingListener` (`on_status`): receive batched view
  diffs and paging state transitions from `CollectionView`.

Planned native traits from [1-architecture-and-ffi.md](1-architecture-and-ffi.md#184-platform-services-implemented-natively)
as additional subsystems are exposed across the FFI boundary:

- `VideoHost` (owns `AVSampleBufferDisplayLayer`, passes its `wid` handle to the player,
  applies EDR, Picture-in-Picture, and `AVDisplayCriteria`)
- `BackgroundTransfers` (`URLSession` background transfer configuration)
- `NowPlaying` (`MPNowPlayingInfoCenter`, `MPRemoteCommandCenter`)
- `Notifications` (`UserNotifications`)
- `NetworkPath` (`NWPathMonitor`)
- `Lifecycle` (scene phase and occlusion)
- `SystemShelf` (shared container snapshot for widgets)
- `AuthSession` (`ASWebAuthenticationSession`)

### C symbols MPVKit must supply at final link

When Xcode links `libakaru_ffi.a` for iOS, MPVKit must provide the following `libmpv` C symbols
declared in `crates/akaru-player/src/mpv/sys.rs`:

- `mpv_client_api_version`
- `mpv_error_string`
- `mpv_create`
- `mpv_initialize`
- `mpv_terminate_destroy`
- `mpv_free_node_contents`
- `mpv_set_option_string`
- `mpv_command_async`
- `mpv_set_property_async`
- `mpv_get_property`
- `mpv_observe_property`
- `mpv_request_log_messages`
- `mpv_wait_event`
- `mpv_wakeup`
- `mpv_stream_cb_add_ro`
- `mpv_render_context_create`
- `mpv_render_context_get_info`
- `mpv_render_context_set_update_callback`
- `mpv_render_context_update`
- `mpv_render_context_render`
- `mpv_render_context_report_swap`
- `mpv_render_context_free`

### System libraries

`akaru-tts` calls `sysctlbyname` and `os_proc_available_memory` from `libSystem` (linked
automatically by Apple SDKs on iOS 18+).
