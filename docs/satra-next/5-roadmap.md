# Part 5: Roadmap

[Back to the blueprint index](README.md)

- [5.1 Strategy](#51-strategy)
- [5.2 Do now in Satra 2](#52-do-now-in-satra-2)
- [5.3 Phases](#53-phases)
- [5.4 Feature parity matrix](#54-feature-parity-matrix)
- [5.5 Quality gates](#55-quality-gates)
- [5.6 Distribution](#56-distribution)
- [5.7 Migrating users from Satra 2](#57-migrating-users-from-satra-2)
- [5.8 Cutover and retirement](#58-cutover-and-retirement)
- [5.9 Risk register](#59-risk-register)

## 5.1 Strategy

**Build in parallel, not inside Flutter.** A strangler approach that embeds the Rust core in the
Flutter app first would need a Dart binding layer that is thrown away, would add to an already
complex Flutter build, and would not help the frontends, which are the larger cost. Satra 2 stays
in maintenance mode while Satra 3 is built alongside it in the same repository.

**Tests are the bridge.** Satra 2's ~245k lines of tests encode years of server quirks and
platform workarounds. They are ported as fixtures (recorded HTTP sessions, scenario tables,
expected state transitions) into `fixtures/` before the matching Rust code is written. Each
behaviour in [part 4, section 4.8](4-current-codebase-audit.md#48-hard-won-behaviours-to-carry-over)
becomes a failing test first.

**Risk first.** Phase 0 proves the four things that could invalidate the architecture: video
composition under native UI on every platform, Slint on Android and TV, extension compatibility
in a pure-Rust JS engine, and the FFI state-flow model at 120 Hz.

**Vertical slices.** From Phase 1 on, every feature lands as a slice through core, facade, Swift
and Slint, so the two frontends never drift apart and parity can be checked at the facade.

**Indicative timeline** for a team of four (two on the Rust core, one on Apple frontends, one on
Slint and Android), with phases overlapping where dependencies allow:

```text
Month         1   2   3   4   5   6   7   8   9  10  11  12  13  14  15  16
Phase 0       ████
Phase 1           ██████████
Phase 2                     ████████
Phase 3                           ██████████
Phase 4                         ████████████████
Phase 5                                       ████████████ (manga: 3.1)
Phase 6                                                 ██████
                                                              ▲ GA
```

## 5.2 Do now in Satra 2

Some findings are security issues that should not wait for the rewrite. Each is a small patch:

1. **S1**: make the Companion Remote server off by default on desktop
   (`lib/services/settings_service.dart:1043-1046`) and bind it only when enabled.
2. **S5**: in the Plex connection race, run the unauthenticated `/identity` check before sending
   `X-Plex-Token` to any HTTP fallback, as the failover path already does.
3. **S6**: prefer HTTPS candidates over lower latency in Jellyfin endpoint selection.
4. **S2**: plan the move off `ice.plezy.app`; at minimum, document the dependency for users.

## 5.3 Phases

### Phase 0: foundations and risk spikes (6 to 8 weeks)

**Deliverables**

- Cargo workspace with the conventions in [part 1, 1.11](1-architecture-and-ffi.md#111-engineering-conventions);
  CI for the core on Linux, macOS and Windows, plus Android and Apple cross-builds (including the
  tvOS nightly slice).
- `SatraKit` skeleton: XCFramework, generated bindings, a SwiftUI test app that subscribes to a
  `CollectionView` fed by synthetic data and applies diff batches.
- `satra-slint` skeleton with desktop and Android shells, `DiffModel`, a windowed rail, and the
  first `satra-focus` traversal.
- **Interface spike** ([part 6](6-interface-and-experience.md)): the Seanime-style shell (icon
  rail, top navigation over a full-bleed banner, the Discover hero carousel, a poster rail with
  genre chips, an episode rail) in Slint on Linux and in SwiftUI on macOS, compared side by side
  with the Seanime reference captures.
- **Video composition spikes**, each playing an HDR10 and an SDR clip with UI drawn above:
  - macOS, iOS, tvOS: `AVSampleBufferDisplayLayer` through Swift `VideoHost`, SwiftUI overlay,
    iOS PiP.
  - Linux: Wayland subsurface under Slint with geometry set in the before-rendering hook; X11
    OpenGL underlay.
  - Windows: Slint in a DirectComposition visual created topmost over an mpv child window, against
    the OpenGL underlay fallback (decides D4).
  - Android: Slint's surface layered over the video and OSD `SurfaceView`s.
- **Extension spike**: Boa isolate thread with `fetch`, `LoadDoc`, `CryptoJS` and the store; `oxc`
  transpilation; ten real marketplace providers (torrent, online, manga) run end to end.
- **Store spike**: redb tables with versioned records; benchmarks at one million rows.
- The Linux torrent test streams a generated 37.5 MB MP4 from a loopback peer into mpv through
  `mpv_stream_cb_add_ro`. Across two debug runs with a 16 MiB/s client download limit, the
  startup gate took 58.2–66.0 ms and the first frame arrived at 81.1–94.8 ms with 5.72–5.92 MB
  downloaded. Seeks to 0.125 s, 6 s and 11.5 s took 6.1–11.2 ms, 33.6–39.5 ms and
  25.1–26.2 ms, respectively. The callback served roughly 11 MB across six byte seeks per
  run, including rereads. Reproduce with
  `cargo test -p satra-torrent --test loopback -- --nocapture`.

**Exit criteria (go or no-go)**

- A 1,000-card rail with artwork scrolls without dropped frames at 120 Hz on a reference Mac and
  iPhone, and at 60 Hz on a reference Android TV box under Slint.
- Video with overlays composes correctly on all platform families; HDR10 output verified on
  macOS and Windows.
- Slint on Android: Latin and CJK text input works in search; D-pad focus traverses rails and
  menus; the state of TalkBack support is known. Decision D5 is made.
- At least eight of the ten sample providers run unmodified in compat mode.
- Decision D4 is made.
- The interface spike passes the fidelity review in [part 6, section 6.10](6-interface-and-experience.md#610-fidelity-and-verification)
  on both frontends, at the scrolling budget above.

### Phase 1: core platform (about 12 weeks)

**Deliverables**

- `satra-types`, `satra-store`, `satra-secrets`, `satra-net` (Happy Eyeballs, endpoint race,
  failover, retry policy, rate limits, token policy), `satra-images`.
- Linux core tracing with redacted rolling logs, an in-memory viewer feed and local diagnostics
  export. The startup and viewer/export controls still need facade wiring.
  [Diagnostics APIs](1-architecture-and-ffi.md#17-errors-logging-and-diagnostics)
- `satra-i18n` imports the 22 Satra 2 locales, validates placeholders and generates Slint
  gettext and Apple string catalogs. Frontend consumption is part of frontend delivery.
  [Application translations](1-architecture-and-ffi.md#121-application-translations)
- Profiles, scopes, settings, the `DomainEvent` bus, `satra-app` facade foundations.
- `satra-player` in production shape: session core, every presenter, thumbnailer, startup
  profiles, HDR and display-match policy, external players, the contract suite.
- `satra-plex` and `satra-mediabrowser` to fixture parity for sign-in, discovery, browse, search,
  hubs, playback initialization and reporting, watch state and external IDs; `ServerSession` and
  `ServerRegistry`.
- `satra-ids` verifies and resolves signed mapping datasets, and `satra-ids-build` builds them
  from public sources or local copies. Release packaging supplies the trusted key and bundled
  snapshot. [ID mapping design](2-core-subsystems.md#21-catalog-and-identity)
- `satra-export` defines the Satra 2 bridge schema. Linux core imports and promotes it into
  native records in one transaction, reports the result and archives the input on first launch.
  [Bridge rollout](#57-migrating-users-from-satra-2)
- A walking skeleton on macOS and Linux first, then iOS, Windows and Android: sign in, home,
  library, title page, play with native controls, progress reported.

**Exit criteria**: a dogfoodable server client on macOS and Linux; startup and time-to-first-frame
budgets met for local and LAN playback; the player contract suite green on every presenter.

### Phase 2: anime core, Seanime parity I (about 10 weeks)

**Deliverables**

- `satra-anilist`: authentication, collection, entry editor, browse and search, seasonal charts,
  airing calendar, statistics, the mutation queue, and local lists without an account.
- `satra-metadata`: ani.zip, Anime-Lists mappings, fillers, AniSkip markers, normalization.
- `satra-parse` and `satra-library`: scanner, matcher, hydrator, watcher, Match Inbox, rules,
  hints, the corpus quality gate.
- The catalog graph and the title page showing local files and server copies together.
- Trackers ported with shared middleware and the persistent write queue.
- Today view, continuity (resume points), playlists, auto-play next with markers.

**Exit criteria**: a 10,000-file anime library scans within budget with at least 99.5 % precision
for automatic matches on the corpus; AniList progress is correct across local and server
playback, including offline replays and rewatches.

### Phase 3: streaming and extensions, Seanime parity II (about 12 weeks)

**Deliverables**

- `satra-ext-runtime` and `satra-ext-seanime`: all provider shims, limits, fetch policy,
  developer mode, conformance harness.
- `satra-market`: repository formats, trust levels, signatures, consent and permission diffs,
  semver updates, the store UI.
- `satra-torrent` implements stream callbacks, startup tail priority, per-reader windows and
  bitrate-driven prefetch within librqbit's cursor API. Strict independent tiers and
  smaller native windows require upstream support. Auto-select, batch file choice and
  seeding policy remain open. [Torrent streaming design](2-core-subsystems.md#262-torrent-streaming)
- `satra-debrid` with all four providers; the online streaming flow with mapping overrides.
- `satra-stream`: source resolver, pre-resolution on focus and at 80 %, the loopback gateway.
- `satra-autodl`: rules, profiles, RSS feed provider, schedule-aware polling, built-in,
  qBittorrent, Transmission and debrid targets, library hints, notifications.
- The `satra-marketplace` repository, the translation pipeline, and the first signed index.

**Exit criteria**: at least 90 % of providers tagged working upstream are classified Compatible
and pass conformance; torrent time-to-first-frame within budget on healthy swarms; an
auto-downloaded episode appears in the library exactly matched through its hint.

### Phase 4: frontend parity (about 14 weeks, overlapping Phases 2 and 3)

**Deliverables**: every row of the parity matrix on every platform, including music, live TV
and DVR, Seerr, downloads, offline mode and sync rules, Watch Together, Discord, deep links,
system shelves, widgets, App Intents, Handoff, Core Spotlight, the shortcut table, settings with
export and import, the interface settings of [part 6](6-interface-and-experience.md#611-interface-settings),
22 locales, IAP builds, and an accessibility pass.

**Exit criteria**: parity matrix complete; core flows pass with VoiceOver, Narrator, Orca and
(if Slint supports it) TalkBack; performance budgets met on every reference device.

### Phase 5: plugins, social and manga (about 10 weeks, partly after GA)

**Deliverables**

- `satra-plugins`: hook bus with the census-ranked Seanime mappings, native declarative UI
  surfaces, graceful degradation for DOM-using plugins.
- WebAssembly component runtime with WIT worlds; `satra-ext` SDK and CLI; published typings.
- Satra Link: pairing, library sharing, peer streaming, watch parties, Companion Remote v2.
- Organize and rename with the undo journal.
- Manga in 3.1 (decision D10): reader, providers, downloads, AniList manga progress.

**Exit criteria**: the 28 DOM-free marketplace plugins run with native UI; Link streams between
two devices on different networks; manga reaches Seanime's feature set.

### Phase 6: migration, beta and cutover (about 6 weeks, from late Phase 4)

**Deliverables**

- The Satra 2 bridge release with the exporter, and the Satra 3 importer.
- Public betas per platform under separate beta identifiers so they install beside Satra 2.
- `scripts/install-macos.sh` rebuilt around `xcodebuild` for the SwiftUI app, keeping the
  `AGENTS.md` contract: release build, install to `/Applications/Satra.app` with bundle ID
  `com.satra.app`, verify name, identifier, icon resources and signature, then a launch check.
- General availability under the existing identifiers on every platform, so Satra 3 upgrades
  Satra 2 in place.

## 5.4 Feature parity matrix

| Area | Satra 2 today | Satra 3 phase | Notes |
|---|---|---|---|
| Plex sign-in, multiple accounts, Plex Home switching | Yes | 1 | |
| Jellyfin and Emby sign-in, Quick Connect, LAN discovery | Yes | 1 | |
| Local profiles with PIN, borrowed connections | Yes | 1 | PIN stays a UI lock |
| Connection racing, failover, relay escape | Yes | 1 | Identity-first, HTTPS-first |
| Home: Continue Watching (deduplicated), Next Up, hubs | Yes | 1 | Generalized deduplication |
| Library browse, filters, sorts, grouping, folders, alphabet jump, shuffle | Yes | 1 | |
| Title pages, extras, related, people | Yes | 1 | Sectioned views |
| Badges and community ratings (MDBList, trackers) | Yes | 2 | |
| Cross-server search, Spotlight palette | Yes | 1 | Plus plugin commands (5) |
| Metadata edit, fix match, tags | Yes | 4 | |
| Collections and playlists | Yes | 4 | |
| Direct play, transcode presets, versions, file info | Yes | 1 | |
| Subtitle search and download, remembered tracks, styling | Yes | 1 | |
| Skip intro and credits, chapters, scrub thumbnails | Yes | 1 | Plus AniSkip (2) |
| Speed, sync, sleep timer, passthrough, channel limit, loudness | Yes | 1 | |
| Shaders (Anime4K and others), ambient lighting | Yes | 1 | |
| PiP, display matching, HDR and Dolby Vision | Yes | 1 | macOS PiP on public API only |
| External players | Yes | 1 | Plus IPC progress tracking |
| Music (gapless, lyrics, queue, mini-player, offline) | Yes | 4 | |
| Live TV and DVR | Yes | 4 | |
| Downloads, sync rules, offline browsing and sync-back | Yes | 1 (engine), 4 (UI) | Operation log |
| Explore rows (Plex Discover, Trakt, MAL, AniList, Simkl, MDBList, Seerr), watchlists | Yes | 2 | |
| Trackers (Trakt, Simkl, MDBList, AniList, MAL) | Yes | 2 | Shared middleware |
| Seerr requests | Yes | 4 | |
| Watch Together (Open Watch Party) | Yes | 4 | Privacy option |
| Companion Remote | Yes | 5 | v2 over Satra Link |
| Discord Rich Presence | Yes | 4 | No upstream relay |
| Android TV Watch Next, tvOS Top Shelf | Yes | 4 | |
| Automotive restrictions, Apple TV remote touch, gamepad | Yes | 4 | |
| Shortcuts, deep links, window management, HiDPI scaling | Yes | 1 to 4 | Native scaling |
| Themes, custom palette, app icons, 22 locales | Yes | 4 | Seanime's interface settings; Satra 2 palettes become accent themes |
| Settings export and import, logs viewer | Yes | 4 | Plus full data export |
| Supporter IAP and donations | Yes | 4 | |
| Updates (Sparkle, WinSparkle, GitHub) | Yes | 6 | |
| AniList as source of truth, list editor, browse, calendar, stats | Partial (tracker only) | 2 | New |
| Local library scanning and matching | No | 2 | New |
| Torrent streaming, debrid streaming, online streaming | No | 3 | New |
| Auto-downloader and torrent clients | No | 3 | New |
| Extensions and marketplace | No | 3 (providers), 5 (plugins) | New |
| Satra Link (Nakama equivalent) | No | 5 | New |
| Manga | No | 5 (3.1) | New |

## 5.5 Quality gates

| Gate | Runs | Blocks |
|---|---|---|
| Unit and property tests (`proptest`) for parsers, matchers, state machines, policies | Every change | Merge |
| Fixture suites ported from Satra 2 (servers, networking, downloads, offline, trackers) | Every change | Merge |
| Player contract suite against every presenter; headless mpv state-machine tests | Every change (headless), nightly (devices) | Merge, release |
| Matching corpus precision and review rate | Every change to `satra-parse` or `satra-library` | Merge |
| Extension conformance against recorded fixtures | Every change to the runtime; marketplace schedule | Merge, index publish |
| Facade parity tests (every command and view reachable from Slint and Swift) | Every change | Merge |
| Snapshot tests: SwiftUI views and Slint components rendered with the software renderer | Every change | Merge |
| UI flows: XCUITest on Apple; Slint flows driven through the debug control socket | Nightly | Release |
| Performance budgets ([part 1, 1.10](1-architecture-and-ffi.md#110-performance-budgets)), including the ported `scripts/perf` D-pad scenarios | Nightly on reference devices | Release |
| Accessibility checks on core flows | Per release | Release |

## 5.6 Distribution

| Platform | Channels | Updates |
|---|---|---|
| macOS | Developer ID, notarized; Homebrew cask; optional App Store build | Sparkle |
| iOS, iPadOS, tvOS | TestFlight and App Store; AltStore and SideStore source | Store or source |
| Windows | MSIX and winget; optional Store build | MSIX updates or the built-in checker |
| Linux | Flatpak; tarball | Flatpak; built-in checker for the tarball |
| Android, Android TV | Play; APK releases | Store or built-in checker |

Update checks send nothing but the request itself. Store-distributed builds may need extension
repositories and torrent features disabled by default to satisfy store policies on downloaded
code and content; this is decided per store before Phase 6 (risk R12).

## 5.7 Migrating users from Satra 2

**The bridge release.** A final Satra 2 update adds "Prepare for Satra 3", which also runs
automatically once after the update:

- It writes a versioned export bundle (the same format as Satra 3's data export) with profiles,
  connections without tokens, settings mapped through the existing export allowlist, hidden
  libraries, scoped player preferences, local play history, the offline progress queue, the
  tracker write queue, sync rules, download records with file paths and MD5 tags, and themes.
- It moves secrets into the OS keychain under Satra 3's service names. On Apple platforms, the
  shared bundle identifier and keychain access group let Satra 3 read them directly.

**The importer.** `satra-export` validates version 1 bridge JSON. Linux
`AppScope::open_with_bridge` discovers the bundle before profile initialization,
commits the staged and native records together, reports new and existing rows and archives the
source after commit. The facade still needs to call this entry point and present the result.
The Satra 2 exporter, keychain migration and reactivation of imported server connections
remain separate release work. [Bridge v1 format](satra2-bridge-format.md)

**Without the bridge.** A user who jumps straight to Satra 3 signs in again, and Satra 3
re-associates existing downloads by scanning the download folders and reading the permanent MD5
tag in each filename, so nothing is downloaded twice.

**Tests.** The Rust importer tests normalized JSON fixtures shaped after Drift v14 and v25.
It covers first launch, native record promotion, repeat import, rollback, scoped preference
types, credential rejection and retry after an archive failure. The bridge release will test
Dart export from every Drift schema version v14 through v25, including the tvOS recovery
mirror and the desktop cross-volume database move.

## 5.8 Cutover and retirement

1. Satra 2 enters maintenance mode at the start of Phase 1: security fixes, crash fixes and the
   bridge release only.
2. Betas ship under beta identifiers next to Satra 2.
3. At general availability, Satra 3 ships under the existing identifiers and replaces Satra 2 in
   place. The Flutter tree moves to `legacy/flutter/`.
4. After one release cycle without needing a Satra 2 hotfix, `legacy/flutter/`, the Flutter CI
   jobs, the vendored packages, the engine tooling and the Go relay's dead endpoints are removed.

## 5.9 Risk register

| ID | Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|---|
| R1 | Slint on Android falls short on IME, accessibility or TV focus | Medium | High | Phase 0 gate; Compose fallback over the same UniFFI facade (decision D5) |
| R2 | Windows composition of Slint over an mpv child window is not achievable | Medium | High | Phase 0 spike; OpenGL underlay fallback for SDR; separate HDR path if needed (decision D4) |
| R3 | Boa is too slow or misses language features some extensions use | Low | Medium | Census-driven shims; providers are I/O-bound; WebAssembly for heavy extensions; a C engine only as a recorded exception |
| R4 | The tvOS Rust target stays Tier 3 | High | Low | Pinned nightly with `build-std` for that slice; CI job (decision D11) |
| R5 | Parity scope is underestimated (Satra 2 is 275k lines of features) | Medium | High | Parity matrix as the definition of done; Satra 2 frozen; vertical slices |
| R6 | The Seanime extension API changes | Medium | Medium | Census on every marketplace sync; versioned compat layer; per-extension reports |
| R7 | Legal exposure from streaming extensions | Medium | High | No content providers shipped; reference mode; inclusion policy and takedown process |
| R8 | Upstream mpv-build changes break app-critical patches | Low | High | Satra-owned fork of the build pipeline; pinned artifacts with checksums |
| R9 | Anti-bot measures break providers without browser TLS fingerprints | Medium | Medium | Measure through conformance; decision D8 for an optional feature |
| R10 | Data migration fails for some users | Medium | Medium | Bridge release, fixture tests per schema version, MD5-tag re-indexing, re-sign-in path |
| R11 | Two frontends drift apart | Medium | Medium | One facade; facade parity tests; vertical slices |
| R12 | Store policies reject downloadable extensions or torrent features | Medium | Medium | Store builds with those features off by default; full builds through direct distribution |
| R13 | The Seanime-style shell clashes with platform conventions (traffic lights, iOS tab bar, TV focus, Liquid Glass) | Medium | Medium | Per-form-factor adaptations in part 6; Phase 0 interface spike; decisions D14 and D15 |
| R14 | YouTube changes break trailer resolution | High | Low | Server trailers first; the resolver ships as a marketplace-updated script; artwork stays still on failure (decision D17) |
