<h1>
  <img src="assets/akaru.svg" alt="Akaru Logo" height="24" style="vertical-align: middle;" />
  Akaru
</h1>

Akaru is a native media and anime app written in Rust. It is a client for **Plex**, **Jellyfin**
and **Emby**, and an anime platform built around **AniList**, with local libraries, torrent and
debrid streaming, and extensions that can run Seanime marketplace providers.

The desktop interface uses [Slint](https://slint.dev), with playback through
[libmpv](https://mpv.io). Platform interfaces share the Rust application core.

> **Status: early development.** Linux is the primary desktop target for this
> release work. See the [roadmap](docs/akaru-next/README.md) for other platforms
> and features in development.

## Install on Arch Linux or CachyOS

The native Arch package is the primary Linux distribution format. Follow the
[Pacman packaging instructions](packaging/README.md#arch-linux-pacman) to build
a package from the checked-out revision. The same guide covers the separate
[portable AppImage path](packaging/README.md#linux-appimage-and-flatpak).

## Building from source

### Prerequisites

- A current stable Rust toolchain
- libmpv and its development headers (`mpv` on Arch, `libmpv-dev` on Debian and Ubuntu)
- On Linux, fontconfig and xkbcommon

### Run

```bash
cargo build --locked --release -p akaru-ytdlp
cargo run --locked --release -p akaru-slint
```

The first command builds the helper that plays and saves links pasted into Spotlight.
Everything else works without it.

`--touch --size 390x844` shows Akaru the way a phone does, in a window of the desktop. A Mac runs it
in the simulators of an iPhone and an iPad and in the emulator of Android, Linux in the emulator. See
[Phones and tablets](docs/akaru-next/8-phones-and-tablets.md).

### Check

```bash
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

For a space-conscious headless desktop run, reuse one Cargo target directory and
omit test symbols and incremental state:

```bash
CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo test --locked -p akaru-slint -- --test-threads=1
```

Cargo's generated artifacts can be much larger than the source or installed app.
After stopping active builds, use `cargo clean` to remove the standard target
directory. For a separate directory you know contains only build artifacts,
use `cargo clean --target-dir /path/to/that/target`. This is not a cache or media
cleanup command for Akaru's runtime profiles.

See [CONTRIBUTING.md](CONTRIBUTING.md) for project structure, testing scope, and
how to make reviewable changes. The [changelog](CHANGELOG.md) covers unreleased
changes without implying that a build has been published.

## Layout

| Path | Contents |
|---|---|
| `crates/akaru-app` | The facade every interface talks to |
| `crates/akaru-slint`, `crates/akaru-ui` | The interface of desktops, phones and tablets |
| `crates/akaru-android` | The start of Akaru on Android |
| `crates/akaru-player`, `crates/akaru-present` | The libmpv player and its video presenters |
| `crates/akaru-plex`, `crates/akaru-mediabrowser`, `crates/akaru-servers` | Plex, Jellyfin and Emby |
| `crates/akaru-anilist`, `crates/akaru-trackers`, `crates/akaru-metadata` | AniList, trackers and metadata |
| `crates/akaru-library`, `crates/akaru-torrent`, `crates/akaru-debrid` | Local files, torrents and debrid |
| `crates/akaru-ext-runtime`, `crates/akaru-ext-seanime`, `crates/akaru-market` | Extensions and the marketplace |
| `crates/akaru-ffi` | The UniFFI boundary for Swift |
| `apple/Phone` | The iPhone and iPad app around the shared interface, and its Simulator tests |
| `apple/` | The SwiftUI app and its packages |
| `tools/` | Developer tools: marketplace translation, i18n, ID tables, running extensions |
| `marketplace/` | The default Akaru marketplace index |
| `crates/akaru-stage` | Made-up services to try and test Akaru against |
| `fixtures/` | Recorded server responses and test media |
| `docs/akaru-next/` | The architecture and roadmap |

## Previous Flutter app

The deprecated Satra 2 Flutter app and its historical release instructions are
kept on the `satra-2` branch.

## License

Akaru is licensed under [GPL-3.0](LICENSE). It began as a fork of
[Plezy](https://github.com/edde746/plezy); see [TRADEMARKS.md](TRADEMARKS.md).

## Acknowledgments

- The upstream [Plezy](https://github.com/edde746/plezy) project
- [Seanime](https://github.com/5rahim/seanime), whose interface and extension ecosystem Akaru builds on
- [mpv](https://mpv.io) and [Slint](https://slint.dev)
- [Cinemeta](https://v3-cinemeta.strem.io/) for popular show and movie releases, artwork and IMDb ratings
- Supports [Plex Media Server](https://www.plex.tv), [Jellyfin](https://jellyfin.org) and [Emby](https://emby.media)
