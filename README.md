<h1>
  <img src="assets/akaru.svg" alt="Akaru Logo" height="24" style="vertical-align: middle;" />
  Akaru
</h1>

Akaru is a native media and anime app written in Rust. It is a client for **Plex**, **Jellyfin**
and **Emby**, and an anime platform built around **AniList**, with local libraries, torrent and
debrid streaming, and extensions that can run Seanime marketplace providers.

One Rust core holds every decision; each platform gets a thin native interface on top of it.
The desktop interface is written in [Slint](https://slint.dev), playback goes through
[libmpv](https://mpv.io), and the Apple interface will be SwiftUI over the same core.

> **Status: early development.** The Linux desktop app signs in to Plex, Jellyfin and Emby,
> browses and plays from them, and links an AniList account. Most of the plan is still ahead;
> see [docs/akaru-next](docs/akaru-next/README.md).

## Satra 2

The Flutter app, Satra 2, is deprecated. Its code is kept unchanged and read-only on the
`satra-2` branch, which is where its releases, iOS sideloading scripts and Flutter build
instructions now live.

## Building from source

### Prerequisites

- A current stable Rust toolchain
- libmpv and its development headers (`mpv` on Arch, `libmpv-dev` on Debian and Ubuntu)
- On Linux, fontconfig and xkbcommon

### Run

```bash
cargo run --release -p akaru-slint
```

### Check

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Layout

| Path | Contents |
|---|---|
| `crates/akaru-app` | The facade every interface talks to |
| `crates/akaru-slint` | The desktop interface |
| `crates/akaru-player`, `crates/akaru-present` | The libmpv player and its video presenters |
| `crates/akaru-plex`, `crates/akaru-mediabrowser`, `crates/akaru-servers` | Plex, Jellyfin and Emby |
| `crates/akaru-anilist`, `crates/akaru-trackers`, `crates/akaru-metadata` | AniList, trackers and metadata |
| `crates/akaru-library`, `crates/akaru-torrent`, `crates/akaru-debrid` | Local files, torrents and debrid |
| `crates/akaru-ext-runtime`, `crates/akaru-ext-seanime`, `crates/akaru-market` | Extensions and the marketplace |
| `crates/akaru-ffi` | The UniFFI boundary for Swift |
| `apple/` | The SwiftUI packages |
| `tools/` | Developer tools: marketplace translation, i18n, ID tables, running extensions |
| `marketplace/` | The default Akaru marketplace index |
| `fixtures/` | Recorded server responses and test media |
| `docs/akaru-next/` | The architecture and roadmap |

## License

Akaru is licensed under [GPL-3.0](LICENSE). It began as a fork of
[Plezy](https://github.com/edde746/plezy); see [TRADEMARKS.md](TRADEMARKS.md).

## Acknowledgments

- The upstream [Plezy](https://github.com/edde746/plezy) project
- [Seanime](https://github.com/5rahim/seanime), whose interface and extension ecosystem Akaru builds on
- [mpv](https://mpv.io) and [Slint](https://slint.dev)
- Supports [Plex Media Server](https://www.plex.tv), [Jellyfin](https://jellyfin.org) and [Emby](https://emby.media)
