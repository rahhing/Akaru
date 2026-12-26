# Akaru Next: architecture and re-code blueprint

Status: proposal for review
Date: 2026-12-10
Baseline: `main` at `3a20f7dc1` (2026-12-04)

This blueprint describes Akaru: a ground-up, fully native rewrite. A shared Rust core is paired
with SwiftUI and AppKit frontends on Apple platforms and a Slint frontend everywhere else. It keeps
everything the current Plex, Jellyfin and Emby client does well, and adds a Seanime-class anime
platform: AniList, local library scanning, torrent, debrid and online streaming, and an extension
ecosystem that can consume the Seanime marketplace.

| Part | Document | Covers |
|---|---|---|
| 1 | [Architecture and FFI boundary](1-architecture-and-ffi.md) | Layers, workspace layout, runtime and state model, persistence, networking, the Rust to Swift and Slint boundary, both frontends, UX concepts |
| 2 | [Core subsystems](2-core-subsystems.md) | Catalog and IDs, AniList and trackers, metadata, library management, streaming, media servers, downloads and offline, social, and the mpv integration |
| 3 | [Extensions and marketplace](3-extensions-and-marketplace.md) | Native extension runtime, Seanime compatibility layer, permissions, the marketplace client, and the translation pipeline for the default Akaru marketplace |
| 4 | [Current codebase audit](4-current-codebase-audit.md) | Every architectural flaw, bottleneck and piece of debt found in Satra 2, with evidence and the rewrite's fix; behaviours that must survive |
| 5 | [Roadmap](5-roadmap.md) | Phases with exit criteria, the feature parity matrix, v2 to v3 data migration, cutover, risks |
| 6 | [Interface and experience](6-interface-and-experience.md) | The Seanime-based interface: information architecture, shell per form factor, visual language, components, pages, player chrome, interaction, settings, and how fidelity is checked |
| 7 | [iOS and iPadOS app](7-ios-app.md) | Milestone 1 of the native iPhone and iPad app: layout, commands, verification, FFI additions and the gaps for milestone 2 |
| 8 | [Phones and tablets](8-phones-and-tablets.md) | The interface on a touch screen: forms, styles, gestures, what is left out, the app shell and the tests |

## Executive summary

**What changes.** Satra 2 is 275k hand-written lines of Dart plus 89k lines of per-platform
native code. Its business logic lives in widgets and global singletons, its player is written four
times, and its UI emulates native platforms through private APIs, a patched Windows engine and a
custom tvOS engine. Akaru moves every decision into one Rust core, makes each frontend a thin,
truly native projection of core state, and writes the player once.

**What Akaru is.** One app that is simultaneously:

- a first-class client for Plex, Jellyfin and Emby, with everything Satra 2 offers today;
- a Seanime-class anime platform: AniList as the source of truth, local library scanning and
  matching, torrent, debrid and online streaming, an auto-downloader, manga, and watch parties;
- an extensible host whose built-in features use the same provider contracts as third-party
  extensions, and which runs Seanime marketplace extensions through a compatibility layer.

**The core idea for users: one title, every source.** A title page shows the episode you are on
and every way to play it, in one list: a local file, a copy on a server, a cached debrid link, a
torrent, an online provider, or a device on Akaru Link. One Play button picks the best by policy.

**Key decisions**

| Area | Decision | Why |
|---|---|---|
| Core | Rust, edition 2024, one Cargo workspace | Shared engine for every platform, memory safety, performance |
| Interface | Seanime's information architecture, layout, visual language and interactions on every platform, redrawn natively, with its own form on phones | The navigation and feel the owner prefers; one design across all form factors |
| Apple UI | SwiftUI, with AppKit/UIKit where SwiftUI falls short | Native rendering, input, text and accessibility; no private APIs |
| Other UI | Slint on Linux, Windows, Android, Android TV | Native-compiled declarative UI with no web runtime |
| Boundary | UniFFI proc-macro facade for Swift; Slint consumes the same facade in-process | Typed, async and coarse; the Element X / matrix-rust-sdk pattern |
| State flow | Core owns state; UI subscribes to snapshots and list diffs; UI sends typed commands | Removes whole-screen rebuilds and widget-owned state machines |
| Video | libmpv owned by a Rust player core; per-platform presenters stay native and thin | One state machine instead of four; video frames never cross the boundary |
| Storage | `redb` (pure Rust) with typed tables and versioned records; secrets in the OS keychain | Pure-Rust policy; access patterns are key and range lookups |
| Networking | `reqwest` + `rustls` (ring provider) + platform verifier; one stack with rate limits | Pure-Rust TLS; one place for timeouts, retries and token policy |
| Torrents | `librqbit`, streamed to mpv through `mpv_stream_cb` with no local HTTP hop | Pure Rust; no loopback server needed for local playback |
| Extensions | Boa (pure-Rust JS) plus Wasmtime components; a Seanime shim layer | Covers every host API used by 192 of the 197 marketplace providers; iOS-safe (no JIT) |
| Marketplace | Signed Akaru index, built by a Rust translation tool on a schedule | Integrity, compatibility labels and licensing safety |
| P2P | `iroh` for Akaru Link (library sharing, watch parties, remote control) | Pure-Rust QUIC with NAT traversal and key-based pairing |

**The ten most important fixes** (full list with evidence in [part 4](4-current-codebase-audit.md)):

1. The playback state machine moves out of a 10.5k-line widget `State` into the Rust player core.
2. Four separate native players (Android 3,478, Apple 2,024, Linux 7.7k, Windows 3.5k lines)
   become one Rust core with thin presenters.
3. mpv position ticks stop crossing platform channels; the UI reads a lock-free snapshot when it
   repaints.
4. Companion Remote stops deriving its secret from public identifiers and stops listening on
   `0.0.0.0` by default.
5. User tokens stop flowing through upstream Plezy's server (`ice.plezy.app`).
6. Secrets move into the OS keychain; the "vault" key no longer sits next to its ciphertext.
7. The 86-member `MediaServerClient` splits into capability traits that local files, torrents and
   extensions can also implement.
8. The HTTP cache stops doubling as the offline store, and gets keys, TTLs and a byte budget.
9. Focus and D-pad navigation stop being 636 hand-wired callbacks.
10. Flutter engine forks (tvOS, Windows DirectComposition, Linux vsync) disappear.

## Principles

These come from Akaru's own history, Seanime's feature set and Caye's stated philosophy
(modular layers, built-ins on the public plugin API, local-first, multi-user, portable data).

1. **Native only.** No Electron, no WebView, no embedded browser engine, no web UI, on any
   platform. Every pixel is drawn by SwiftUI/AppKit/UIKit or Slint.
2. **The core decides, the UI renders.** Frontends hold no business logic, no playback state
   machine and no network code. Anything two frontends would both need lives in Rust.
3. **Built-ins use the public contracts.** Plex, Jellyfin, AniList, debrid, RSS and the local
   library implement the same provider traits that extensions implement.
4. **Local-first.** Every screen renders from the local store first; the network refines it.
   The app is fully usable offline for anything already downloaded or scanned.
5. **One title, every source.** Availability is resolved per episode across all sources.
6. **Permissioned extensibility.** Extensions declare what they need; users approve; any change
   in permissions needs a new approval.
7. **Portable data.** Watch history, lists, matches and settings export to an open format.
8. **Private by default.** No telemetry. The app identifies itself as `Akaru/<version>` and
   nothing more. No user data passes through Akaru-operated servers unless a feature has no
   alternative, and then only the minimum.
9. **Measured performance.** Performance budgets are release gates, not aspirations
   ([part 1, section 1.10](1-architecture-and-ffi.md#110-performance-budgets)).
10. **Accessible from day one.** Native accessibility, focus, Reduce Transparency, Bold Text and
    reduced motion are honoured through platform APIs.

## Decisions that need your sign-off

Each is discussed where it arises; the recommendation is listed first.

| # | Decision | Recommendation | Alternatives |
|---|---|---|---|
| D1 | Storage engine | `redb` (pure Rust) | SQLite via `rusqlite` (C) |
| D2 | Apple minimum OS | macOS 15, iOS/iPadOS 18, tvOS 18; Liquid Glass on 26+ via availability checks | 26-only (simpler, drops more users); keep 14/15.5 (much more fallback code) |
| D3 | Android ExoPlayer backend (12.5k Kotlin lines) | Not in 3.0; mpv only; revisit after parity behind the same player contract | Port at launch |
| D4 | Windows video composition | Decided by a Phase 0 spike (DirectComposition visual over an mpv child window vs OpenGL underlay) | |
| D5 | Slint on Android | Go/no-go gate in Phase 0 (IME, accessibility, TV focus, video layering); Kotlin + Compose over the same UniFFI facade is the fallback | Compose from the start |
| D6 | Server-side infrastructure | Keep only a minimal Trakt token-exchange relay under a Akaru-owned domain; everything else serverless | Ship the Trakt secret in the binary as today |
| D7 | Default marketplace hosting | Reference mode: index pins upstream URLs and hashes; rehost only when the licence allows | Rehost everything |
| D8 | Browser-TLS impersonation for extension `fetch` | Off; consider an optional, separately built feature only if the census shows real breakage. Measured: see the latest `marketplace/reports/summary.md`, where `live-bot-challenge` counts the providers it would recover | Always on (needs a C TLS stack) |
| D9 | Headless-browser extensions (5 providers use `ChromeDP`) | Opt-in, desktop only, driving a user-installed Chromium over CDP | Unsupported |
| D10 | Manga | Akaru.1 (after streaming parity) | In 3.0 |
| D11 | tvOS on a Tier 3 Rust target | Accept: pinned nightly with `build-std` for the tvOS slice only | Drop tvOS |
| D12 | Repository layout | Same repository; Rust workspace at the root; Flutter moves to `legacy/` at cutover | New repository |
| D13 | Store-distributed builds (App Store, Play) | Extension repositories and torrent features off by default there; full features through direct distribution | Same features everywhere, accepting review risk |
| D14 | Shell on phones and tablets | **Decided:** the same interface everywhere, laid out again for a finger, with a phone form per style ([part 8](8-phones-and-tablets.md)) | Seanime’s layout with a bottom bar on phones; native chrome on every Apple device |
| D15 | Phone navigation | **Decided:** each phone style draws its own navigation at the thumb; Full picture is the default ([part 8](8-phones-and-tablets.md)) | One bottom bar with five slots for every style; a hamburger with a drawer |
| D16 | Themes | **Decided:** dark only for now, without hard-coding it: the scheme is a theme parameter and components use semantic tokens ([part 6, section 6.4.2](6-interface-and-experience.md#642-themes)) | Ship a light scheme in 3.0; hard-code dark |
| D17 | Trailers without a web view | **Decided:** never YouTube's embedded player; server trailers first; YouTube trailers through a Akaru-maintained resolver script on the Boa extension runtime, played in Akaru's own player (muted previews in one shared low-resolution mpv instance); off in store builds | `rustypipe` (links QuickJS, a C library); server trailers only; YouTube's embedded player |

Four security findings should be fixed in Satra 2 now rather than waiting for the rewrite; see
[part 5, section 5.2](5-roadmap.md#52-do-now-in-satra-2).

## Inputs and method

- **Satra 2 audit.** Read-only audit of the playback/mpv stack, the core/data/services layer, and
  the UI/build/tooling layer, each verified against code and git history (4,150 commits since
  2025-10-18). Severity and evidence are in [part 4](4-current-codebase-audit.md).
- **Seanime reference.** Source read of `5rahim/seanime` at `d4d58b22` (version 3.10.5,
  2026-11-21): architecture, AniList client, metadata, scanner, streaming, players, and the full
  extension system. Nothing was built or run.
- **Seanime marketplace snapshot.** All 300 entries of the referenced `Main.json` were fetched on
  2026-12-10 with every manifest and payload, and their use of host APIs was counted
  ([part 3, section 3.1](3-extensions-and-marketplace.md#31-what-the-marketplace-actually-uses)).
- **Caye.** Product philosophy and roadmap from `usecaye.com` (pre-alpha, a self-hosted
  multi-user media server with a TypeScript plugin SDK).
- **Seanime's "what's next" page** returned only the site's marketing content when fetched (it is
  rendered client-side), so Seanime's direction is inferred from its current source and changelog.
