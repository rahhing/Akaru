# Part 1: Architecture

[Back to the blueprint index](README.md)

- [1.1 Layer model](#11-layer-model)
- [1.2 Repository and workspace layout](#12-repository-and-workspace-layout)
- [1.3 Runtime and concurrency model](#13-runtime-and-concurrency-model)
- [1.4 State, commands and views](#14-state-commands-and-views)
- [1.5 Persistence](#15-persistence)
- [1.6 Networking](#16-networking)
- [1.7 Errors, logging and diagnostics](#17-errors-logging-and-diagnostics)
- [1.8 The boundary between core and interface](#18-the-boundary-between-core-and-interface)
- [1.9 The interface](#19-the-interface)
- [1.10 Performance budgets](#110-performance-budgets)
- [1.11 Engineering conventions](#111-engineering-conventions)
- [1.12 Key crates](#112-key-crates)

## 1.1 Layer model

```text
┌───────────────────────────────── Interface ─────────────────────────────────┐
│ Slint (Rust, in-process): one interface for every device                    │
│ Linux · Windows · macOS · iPhone · iPad · Android · Android TV              │
└──────────────────────────────────────┬──────────────────────────────────────┘
                                       │ direct Rust calls
┌──────────────────────────────────────▼──────────────────────────────────────┐
│ akaru-app: the facade. Views (snapshot + diffs), typed commands, routes,    │
│ actions.                                                                    │
├─────────────────────────────────────────────────────────────────────────────┤
│ akaru-core: AppScope → ProfileSession → services, DomainEvent bus, HookBus  │
│ Satra 2 bridge promotion · tracing and local diagnostics                   │
├──────────────┬──────────────┬──────────────┬──────────────┬────────────────┤
│ catalog, IDs │ library:     │ streaming:   │ media        │ extensions:    │
│ AniList,     │ scan, parse, │ resolver,    │ servers:     │ JS (Boa),      │
│ trackers,    │ match,       │ torrent,     │ Plex,        │ WASM (Wasmtime)│
│ metadata     │ organize     │ debrid, HLS  │ MediaBrowser │ market, hooks  │
├──────────────┴──────────────┴──────────────┴──────────────┴────────────────┤
│ player (libmpv) · store (redb) · net (reqwest + rustls) · secrets · images  │
│ downloads · offline op-log · Akaru Link (iroh) · i18n                       │
└─────────────────────────────────────────────────────────────────────────────┘
 Native presenters (thin, per platform): video surface, PiP, display mode,
 background transfers, keychain, Now Playing, notifications, system shelves
```

Rules that keep the layers honest:

- The interface depends only on `akaru-app`. It never sees a backend client, a database handle or
  an HTTP type.
- `akaru-core` depends on domain crates; domain crates never depend on `akaru-core` or on each
  other's internals. Cross-domain coordination happens in core services or through events.
- Native presenters implement narrow traits declared in Rust (section 1.8.2). They own only
  what the OS forces them to own: views, layers, surfaces, system sessions.

## 1.2 Repository and workspace layout

One repository. The Rust workspace sits at the root; the Flutter app moves to `legacy/flutter/`
at the start of the cutover phase ([part 5](5-roadmap.md)).

```text
Cargo.toml                     workspace, edition 2024, shared dependency versions
crates/
  akaru-types                  ID newtypes, time, language codes, shared enums
  akaru-store                  redb schema, typed tables, record versioning, migrations
  akaru-export                 Satra 2 bridge JSON and transactional import records
  akaru-secrets                SecretStore trait, desktop implementations
  akaru-net                    HttpStack, Happy Eyeballs, endpoint race, retry, rate limits
  akaru-images                 fetch, resize, encode, disk cache, blurred backdrops
  akaru-ids                    ID mapping service and signed mapping dataset
  akaru-anilist                AniList auth, GraphQL catalog, local lists, snapshots, replay
  akaru-trackers               MAL, Trakt, Simkl, MDBList, shared auth and replay queue
  akaru-metadata               anime metadata providers, normalization, offline snapshots
  akaru-parse                  release and file name parser (pure Rust)
  akaru-library                scanner, matcher, hydrator, watcher, review, organizer
  akaru-servers                capability traits, ServerSession, ServerRegistry
  akaru-plex                   Plex backend
  akaru-mediabrowser           Jellyfin backend with the Emby dialect
  akaru-torrent                librqbit session, indexed startup gate, seekable mpv streams
  akaru-debrid                 TorBox, Real-Debrid, AllDebrid, Premiumize
  akaru-stream                 source resolver, loopback gateway, HLS rewrite fallback
  akaru-autodl                 release evaluation, scoring profiles, RSS, queue, torrent client APIs
  akaru-downloads              server-media download engine and platform adapters
  akaru-offline                watch-state operation log and sync
  akaru-player                 libmpv sessions, commands, snapshots, read-only stream protocols
  akaru-present                presenter traits plus Wayland, Win32 and Android presenters
  akaru-ext-runtime            Boa and Wasmtime hosts, host APIs, limits, fetch policy
  akaru-ext-seanime            Seanime compatibility shims, manifest import, TS transpile
  akaru-market                 repositories, index format, signatures, installs, updates
  akaru-plugins                HookBus, declarative UI tree, plugin surfaces
  akaru-link                   iroh transport: library sharing, watch parties, remote
  akaru-watchparty             Open Watch Party protocol client
  akaru-integrations           Discord RPC, desktop media controls, system shelves data
  akaru-core                   AppScope, ProfileSession, services, bridge promotion, diagnostics
  akaru-app                    facade: views, commands, routes, actions (UI-agnostic)
  akaru-focus                  spatial focus engine for Slint (D-pad, keyboard, gamepad)
  akaru-slint                  Slint interface of desktops, phones and tablets
apple/Phone/                   Xcode project of the iPhone and iPad app, and its Simulator tests
packaging/android/             Java classes and build script of the Android app
tools/
  akaru-market-translate       Seanime marketplace translation pipeline (part 3)
  akaru-ext                    extension developer CLI (init, test, pack, sign)
  akaru-ids-build              builds and signs the public catalog ID index
  akaru-i18n                   generates the .po files of Slint from one source
  akaru-devctl                 debug control client (successor of scripts/agent.mjs)
fixtures/                      ported test fixtures from Satra 2 (HTTP recordings, scenarios)
legacy/flutter/                Satra 2 until it is retired
```

Crate boundaries follow ownership of data, not layers of code. Each backend crate is split by
concern from the start (transcode decisions, subtitles, reporting, lookup, images), so no
`plex_client.dart`-sized module can form again.

### 1.2.1 Application translations

`tools/akaru-i18n/catalogs/<locale>.json` is the application translation source. The tool
imports all 22 Satra 2 Slang locales and preserves their dotted keys, named interpolation
and cardinal plural branches. JSON keeps the source diffable and preserves the language
variants and translator context independently of Slint's formatting syntax.

Each catalog has a `messages` object keyed by stable dotted ID. A message is a string or an
object with cardinal forms named `zero`, `one`, `two`, `few`, `many` and `other`. English
defines every message and supplies `one` and `other` for plurals. Localized messages may
be omitted for English fallback and localized plurals must provide `other`. An optional
`comments` object in `en.json` supplies translator notes keyed by message ID. The dotted
ID itself is the gettext context.

Write interpolation as `${name}` and the plural selector as `${n}`. Arguments besides the
selector appear in every form and may be reordered. Validation rejects missing, additional
and malformed placeholders before output. A translated branch that implies its fixed count
can use an explicit `{"implicit_count": "..."}` form, as in the imported Spanish singular
for `mediaMenu.deleteEpisodeCountWarning`. That form still validates every other argument.
The Slang importer recognizes that existing wording and records the exception explicitly.

From the workspace root, `cargo run -p akaru-i18n -- generate` writes to
`target/akaru-i18n`. The migration command `cargo run -p akaru-i18n -- import` reads
`lib/i18n/*.i18n.json` and writes the source catalogs. Both commands accept an input and
output directory as positional arguments. Use a separate output directory when refreshing
the import so any edits made to the Rust-era catalogs can be merged.

Slint passes `target/akaru-i18n/slint` as an absolute path to
`slint_build::CompilerConfiguration::with_bundled_translations`. Each catalog is
`<locale>/LC_MESSAGES/akaru-slint.po`, using the crate name as the gettext domain. Write
`@tr("library.items" => "{n} item" | "{n} items" % count)` for that example message.
Pass ordinary arguments in alphabetical placeholder-name order and reference them as
`{0}`, `{1}` and so on. Slint supplies `{n}` from the count. The catalogs use GNU
integer plural rules for each locale. Missing translated forms use the locale's
`other` form.

The source catalogs and small golden fixtures belong in the repository. Full generated
catalogs stay under `target/` until the interface packages them.

## 1.3 Runtime and concurrency model

**Threads**

| Thread or pool | Owner | Work |
|---|---|---|
| Tokio multi-thread runtime, `clamp(cores − 1, 2, 6)` workers | `AppCore` | All network and service work |
| Tokio blocking pool | `AppCore` | File system, image decode, hashing |
| Rayon pool, bounded to half the cores | `akaru-library` | Parsing and scoring during scans |
| One event thread per mpv session | `akaru-player` | Drains `mpv_wait_event`, publishes snapshots |
| One render thread per presenter that renders | `akaru-present` | Wayland and OpenGL render paths |
| One thread per JS extension isolate | `akaru-ext-runtime` | Boa contexts (not `Send`) with a job queue |
| UI main thread | frontend | Never blocked by core; receives batched diffs |

**Scopes instead of generation counters.** Satra 2 uses 863 `unawaited(...)` calls and
`_profileGeneration` checks after every await. Akaru uses structured scopes:

- `AppScope` lives for the process: store, network stack, player, extension host, market.
- `ProfileSession` lives while a profile is active: servers visible to it, trackers, AniList
  account, sync rules, offline queue, Seerr, Akaru Link identity.
- `ViewScope` lives while a frontend holds a view subscription.

Each scope owns a `CancellationToken` and a `TaskTracker` (`tokio-util`). The app owns the
runtime and issues child tokens and task permits to profile sessions, views and subscriptions.
A switch verifies the incoming profile, cancels and drains the outgoing profile and its
descendant tasks, then publishes the new active profile. Explicit `App::shutdown().await`
drains work, including any blocking storage and password jobs already running.

**Profiles.** The app creates a local profile on first open.
- **Startup.** It reopens the unprotected profile used most recently (`last_used_at`, set by
  `switch_profile`). If every profile is protected, no profile is active and the frontend shows
  the profile picker.
- **PINs.** `create_profile` and `set_profile_pin` accept an optional four-digit PIN.
  - Argon2id hashes it with a random salt on the blocking pool.
  - The secret store holds the verifier (`profile-pin/<id>`), and the profile record holds its
    opaque reference.
  - Creating a protected profile writes the verifier before publishing the profile, and rolls
    it back if the store write fails.
- **Profile record.** Each profile has a name, an optional picture, a last-used time and a
  `set_up` flag that ends onboarding. The picture is a 256 px PNG of at most `MAX_AVATAR_BYTES`
  in the `profile_avatars` table; the frontend crops and scales it. The record is at version 3
  and upgrades from version 2.
- **Editing.** `rename_profile`, `set_profile_pin`, `set_profile_avatar` and
  `finish_profile_setup` act on the active profile and emit `ProfileUpdated`.
- **Deleting.** `App::delete_profile` refuses to remove the last profile. Otherwise it:
  - signs the profile out of AniList and every tracker;
  - forgets its server connections and their tokens;
  - removes its settings, picture, watch history and PIN verifier;
  - leaves no profile active, and emits `ProfileDeleted`.

The application and active profile publish watch and settings changes after their store
transactions commit.

**Services** are structs behind `Arc`, constructed with their dependencies (no global
singletons). Long-lived mutable state lives in actors with an `mpsc` inbox. Short critical sections
use `parking_lot` locks; no lock is held across an `.await`.

**Events.** One typed `DomainEvent` enum on a `tokio::sync::broadcast` channel per scope replaces
Satra 2's four static notifiers (`WatchStateNotifier`, `DeletionNotifier`,
`LibraryRefreshNotifier`, `LibraryContentNotifier`): `WatchStateChanged`, `ItemDeleted`,
`LibraryChanged`, `ScanProgress`, `DownloadProgress`, `ExtensionsChanged`, and so on. The same
events feed the plugin `HookBus` ([part 3](3-extensions-and-marketplace.md#35-plugins-hooks-and-native-ui)).

## 1.4 State, commands and views

The core is a headless app. Frontends interact with it in four ways.

**Commands** are typed async methods with typed results: `mark_watched`, `play`,
`set_list_entry`, `install_extension`. They validate, mutate, persist and emit events.

**Views** are subscriptions. Opening a screen creates a view object in the core; the frontend
receives one snapshot, then diffs. Lists use `VectorDiff` semantics (from `eyeball-im`): reset,
append, insert, set, remove, truncate, clear. Scalars use a single-value observable. Diffs are
coalesced into at most one diff batch per subscription per 16 ms.

`App::start` opens the profile store and restores saved server connections on the core runtime.
`StartConfig::synthetic_catalog` also enables the deterministic developer catalog within the
same app. Its synchronous `home()`, `library(LibraryQuery)`, `title(&key)` and
`spotlight(query)` surfaces supply demo artwork, episodes, filters and Discover rails.
`App::synthetic()` remains an in-memory fixture for isolated catalog tests.

A frontend can await `restore_servers` for the connection summaries. It renders a credential
challenge from `SignInState` and calls `poll_sign_in` while the challenge is pending. The
password command and Plex server selection finish by returning a `ServerSummary`.
`MediaError` gives the frontend a short message and retains typed causes for diagnosis.

With the server catalog selected, `home()` provides Continue Watching, On Deck and Recently Added immediately and
fills them on the core runtime. `server_home` awaits the rails and surfaces load errors.
`server_libraries` lists the libraries for one server. `server_library` opens the first page
for a server and library ID. `server_title` returns the title header, a flat episode view, and
the season views with their episodes. Server keys stay stable from the home and library cards
through the title, artwork and playback calls.

`CollectionView::subscribe()` returns a bounded `ViewSubscription<Card>` with async `recv()`
and nonblocking `try_recv()`. The first update is `ViewUpdate::Snapshot(Vector<Card>)`, and
subsequent updates are `ViewUpdate::Diffs(Vec<VectorDiff<Card>>)`. Apply diffs in order.
A slow subscriber can receive `VectorDiff::Reset` with the current collection. The initial
snapshot and the subscriber's position are captured together. `load_more()` appends one page,
and `set_viewport(first, last)` requests a page near the end of the loaded collection. On server
collections both commands schedule at most one HTTP request per collection. A separate
`paging_status` view reports readiness, loading, exhaustion or a typed page failure.
Calling `load_more` after a page failure retries the same offset. `total_count()` exposes the
synthetic match count or the server-supplied total as soon as it is known. A paged collection
with no advertised total learns its loaded count upon exhaustion.

`CollectionView::subscribe_with` takes a `Send + 'static` callback and returns a subscription
guard. The callback runs on the core runtime. A Slint relay schedules the complete update
with `slint::invoke_from_event_loop` and applies it to its model on the UI thread. Creating
either subscription requires no frontend Tokio runtime. Keep its guard alive for the lifetime
of the consumer, and drop it or call `cancel()` on callback subscriptions to stop delivery.
Subscriptions retain their views. Profile switches close views of the outgoing profile and
the frontend opens fresh views for the incoming profile. A callback should return after
scheduling its update so scope shutdown can drain promptly.

`App::actions(&key)` derives availability from cached item metadata. `perform(action)` opens the
title or player route and applies watch-state changes through the server capability. Successful
server watch changes publish a domain event and update the watched state in subscribed
collections. Episode playback uses the server item in the episode's availability.

`prepare_playback` resolves a server item through its playback capability and returns a
`PlaybackSession` with the selected source. Its parts carry verified URLs, request headers and
timeline offsets. The source also carries the selected version, initial part and seek time,
negotiated delivery method, subtitle streams and markers. `prepare_play_link` resolves a
`Route::Play` target against the active profile. It accepts a server item or external catalog
IDs, and chooses an episode for series links. `PlaybackSession::stream_headers` checks the
current connection and verified origin and path every time a platform transport resolves a
media or subtitle URL. The application facade has no libmpv dependency. The platform player adapter opens the selected part and translates its
lifecycle and position samples into `PlaybackSession::report` calls through a serial async
consumer. The listener can enqueue an event and return on the player thread. Reports use
whole-title positions. Add the part's `timeline_offset` to a part-relative player position.

A screen is several small views, not one. The title page in Satra 2 is one `State` with ~238
fields where every `setState` rebuilds 5,288 lines of layout. In Akaru it is separate views for
the hero, the source list, the season picker, the episode list (virtualized), cast, extras and
related titles. Updating one season's watched count touches one row.

**Routes** are a typed `Route` enum produced by the core: deep links, notifications, plugin
`navigateTo` and Spotlight results all resolve to a `Route`. The interface maps routes to its
navigation stack model. The `akaru://` grammar from
`lib/services/deep_links/deep_link.dart:10-27` is preserved verbatim.

**Actions** are a typed `MediaAction` enum whose availability the core computes per item (mark
watched, add to list, download, match, delete, request, share to Watch Together, and so on).
Context menus, action bars and plugin action buttons are rendered from it. This replaces the
stringly-typed `_dispatchListSelection` in `lib/widgets/media_context_menu.dart:847` and moves the
business actions out of widget state.

## 1.5 Persistence

**Engine.** One `redb` file per installation (`akaru.redb`), opened once at startup. redb is
pure Rust, ACID, crash-safe and supports concurrent readers with a single writer, which matches a
media app's workload. Values are `serde` records encoded with `postcard` inside a small envelope
`{ schema_version, payload }`; each table has an explicit upgrade function per version.

Why not SQLite: the conventions prefer pure-Rust crates whenever one covers the need, and here one
does. The data is accessed by key, by range and through a handful of secondary indexes. Seanime
and Satra 2 both end up storing JSON blobs inside SQL anyway. The trade-off is no ad-hoc SQL; the
plugin `$database` API is a typed facade regardless. Decision D1 in the [index](README.md).

`Store` provides read and write transactions with `TableSpec<Key, Record>`, typed key and range
reads and atomic multi-table commits. `Record::VERSION` selects the current payload schema and
`Record::upgrade` decodes older payloads. Reads upgrade them in memory. An explicit
`WriteTable::migrate` persists the upgraded rows in the calling transaction, and newer
record versions fail with a typed error. The initial tables used by the app are `profiles`,
`settings` and `watch_state`.

**Phase 0 measurement.** One release-mode run on Linux x86-64, Ryzen 7 9800X3D, Btrfs, with
default durability, one write transaction and a warm filesystem cache for the reads and
reopen. The million-row file was 67,203,072 bytes.

| Operation | Measured time |
|---|---:|
| Insert 1,000,000 rows and commit | 523.54 ms |
| 100,000 distributed point reads | 35.08 ms total, 351 ns/read |
| Scan an 800,000-row key range | 43.17 ms total, 54 ns/row |
| Reopen after closing the database | 3.57 ms |

Run with `CARGO_TARGET_DIR="$PWD/target/agents/core" TMPDIR="$PWD/target/agents/core" cargo test --release -p akaru-store --test store million_rows -- --ignored --nocapture`.

**Tables** (each with stable string discriminants for enums, never ordinals)

| Group | Tables |
|---|---|
| Identity | `profiles`, `server_installation`, `server_profiles` |
| Catalog | `titles`, `id_links`, `episodes`, `title_sources` |
| Library | `library_roots`, `local_files`, `file_fingerprints`, `match_rules`, `scan_runs`, `review_items`, `organize_journal` |
| Progress | `watch_ops` (operation log), `watch_state` (materialized), `continuity` (resume points) |
| Trackers | `tracker_accounts` (no secrets), `tracker_queue`, `anilist_entries`, `anilist_collection_meta` |
| Caches | `http_cache` and the artwork index live with their bounded caches. Durable metadata has its own tables. |
| Offline | `offline_items`, `offline_parts`, `offline_streams`, `offline_artwork` (normalized, written by the download pipeline) |
| Downloads | `downloads`, `download_owners`, `sync_rules`, `transfer_state` |
| Streaming | `torrent_sessions`, `debrid_items`, `online_mappings`, `autodl_rules`, `autodl_profiles`, `autodl_items` |
| Extensions | `ext_installed`, `ext_grants`, `ext_config`, `ext_kv` (namespaced, with quotas), `market_repos` |
| App | `settings` (one typed record per settings group), `playlists`, `history`, `ui_state` |

**As built for continuity.** Playback keys resume points by profile, canonical title and
episode. A mapped server episode and a scanned local copy share the same key. Playback saves
the position on start, during playback at ten-second intervals, and on pause, seek or stop.
When a source opens, an explicit start time takes precedence over the shared resume point. A
server bookmark is the fallback for a server source. At the watch threshold, one transaction
records the run in `watch_ops`, updates `episode_watch_state` and clears any older resume
point. `watch_state` holds the core watched flags. The run ID keeps repeated completion
reports from counting the same play twice. The first terminal event governs the run, so a
completion report arriving after a stop preserves the stop's recorded state.

**Secrets never touch the store.** Tokens, API keys, cookies and extension config fields of type
`secret` go through `SecretStore`: Keychain on Apple, Windows Credential Manager, the Secret
Service over D-Bus via a pure-Rust client on Linux, and the Android Keystore. The store keeps only
an opaque secret reference. The desktop implementation uses keyring's standard platform backends,
including zbus Secret Service on Linux; phones and tablets use the keyring stores for iOS and
Android. An in-memory implementation is available for tests and the synthetic facade. The server
profile record is keyed by local profile and verified server ID. It stores the protocol, display name,
reported version, user ID where the protocol needs it, endpoint choices, and opaque secret
reference. Credential updates publish a fresh secret reference after the database commits.

**Search** runs on an in-memory index of titles, people and settings built from the store in the
background at startup, matched with `nucleo`. No full-text engine is needed for local data;
server-side search stays on the servers.

**Portability.** `Export my data` writes a versioned JSON bundle of user-owned state (lists,
progress, matches, rules, settings, installed extensions without secrets). Import accepts the
same bundle, which is also the format the Satra 2 bridge release emits ([part 5](5-roadmap.md#57-migrating-users-from-satra-2)).
On Linux, `AppScope::open_with_bridge` imports the Satra 2 bundle before core creates a
default profile or chooses the active session. Staging and native records share a redb
transaction. The startup result includes section counts and the outcome of archiving the
input after commit. [Bridge v1 format and file locations](satra2-bridge-format.md#linux-first-launch)

## 1.6 Networking

One `HttpStack` in `akaru-net`, used by every crate and by extension `fetch`:

- `reqwest` with `default-features = false`, `rustls` using the `ring` provider (no `aws-lc-rs`),
  HTTP/2, gzip and brotli, and `rustls-platform-verifier` for OS trust stores. The Android rule
  of trusting user CAs only for non-public hosts (`lib/utils/certificate_trust.dart`) is kept.
- A custom connector implementing Happy Eyeballs, ported from `lib/utils/happy_eyeballs.dart`
  (50 ms resolution delay, 250 ms stagger) with its 27 test cases.
- `EndpointRace` and `Failover` as pure state machines with an injected clock, ported with their
  test cases from `lib/utils/endpoint_race.dart` and `lib/utils/failover_http_client.dart`.
- `RetryPolicy`: classified errors, jittered exponential backoff, one overall deadline. Retry
  layers never stack.
- `governor` token buckets per service: AniList (target 80 per minute against its 90 limit),
  Trakt, Simkl, MAL, ani.zip, TMDB, each debrid provider, and each extension.
- Token policy in one place: a credential is attached only after the endpoint's identity is
  verified, and never to plain HTTP unless the user marked that server as LAN-only HTTP.
  Tokens go in headers; URLs that must carry one (Plex image transcodes) are signed at request
  time and never persisted.
- `User-Agent: Akaru/<version>`. No other identifying data.
- Optional DNS-over-HTTPS via a pure-Rust resolver, and system proxy support.
- An SSRF guard used for extension traffic: private, loopback and link-local ranges are refused
  unless the extension holds the `network.local` permission.

## 1.7 Errors, logging and diagnostics

**Errors.** Every crate defines enums with one variant per failure carrying typed data, for
example `NetError::Timeout { phase: TimeoutPhase }`, `NetError::Status(u16)`,
`PlexError::TerminationCode(i32)`, `ScanError::RootUnavailable { root: LibraryRootId }`. No
`Other(String)` and no catch-alls. The facade maps them to enums with a presentable category and
the typed payload, so the interface can match exhaustively.

**Logging.** On Linux the application calls `akaru_core::diagnostics::init` once with
`akaru_core::linux_data_directory()` and a `LogConfig`. The `tracing` layer sanitizes event
and span fields before publishing the same entries to `logs/akaru.log` and the in-memory ring.
It removes authorization headers, tokens, signed query parameters, URL userinfo, and optionally
file paths. The defaults retain 512 entries in memory and four roughly 1 MiB JSON Lines files,
including the active file. The viewer reads `Diagnostics::recent_logs` in chronological order.
The diagnostics handle exposes the last file write error separately from the viewer.

**Export diagnostics.** `diagnostics::export` writes a local versioned JSON file to a user-chosen
destination. It contains recent entries from this run, the Akaru and platform versions, portable
interface settings and the server kinds supplied by the facade. Export always removes file paths,
and omits server addresses by default, including known hosts and addresses in logs. Opting in
adds sanitized endpoint addresses. Export has no telemetry, upload or crash reporting.

**Debug control.** Debug builds expose a local control socket (Unix socket or named pipe, with a
per-launch token) offering the same 13 commands and 10 settings scopes as today's
`ext.akaru.agent` VM-service extension, so automated workflows driven by `scripts/agent.mjs` move to
`tools/akaru-devctl` unchanged in spirit.

## 1.8 The boundary between core and interface

### 1.8.1 Principles

1. **Coarse, typed, async.** One call per user intent, never per property. There is no JSON or
   string-keyed property bag.
2. **One-way state.** Core to UI: snapshots and diffs. UI to core: commands. Nothing else.
3. **No per-frame traffic.** Video frames, audio and mpv position ticks never cross the boundary.
   The player publishes a snapshot that the UI pulls when it repaints. Reading it is a synchronous
   read of an `ArcSwap` cell: no locks and no thread hop.
4. **Platform capabilities flow inward through traits.** Where the core needs the OS, such as for
   secrets or video surfaces, it declares a trait and each system gets its implementation.
5. **One facade.** `akaru-app` defines everything the interface may touch. Internal types are never
   exported, so the core can be refactored without touching the interface.

### 1.8.2 What each system provides

| Need | Where it comes from |
|---|---|
| Secrets | `SecretStore`: Keychain, Credential Manager, Secret Service, Android Keystore |
| Video | the presenters in `akaru-present` ([part 2, section 2.12.3](2-core-subsystems.md#2123-presentation-per-platform)) |
| Buttons of the system for what plays | MPRIS2 on Linux, System Media Transport Controls on Windows, MediaPlayer on Apple's systems, `MediaSession` on Android |
| Sign-in in a browser | the system browser with a loopback listener on `127.0.0.1`, or the PIN flow; a page inside Akaru on an iPhone or iPad |
| Downloads after Akaru was left, notifications, links and leaving the app on a phone | [part 8, section 8.5](8-phones-and-tablets.md#85-the-app-around-it) |

On Linux, Slint owns `org.mpris.MediaPlayer2.akaru.instance<pid>` while a player item is loaded.
The service identifies itself as Akaru and uses `akaru` for both the window app ID and the
MPRIS desktop entry. Linux packages install `assets/akaru.desktop` in the XDG applications
directory and `assets/akaru.svg` as the `akaru` application icon.

### 1.8.3 Slint binding

`akaru-slint` links `akaru-app` directly. A generic `DiffModel<T>`
(`crates/akaru-slint/src/diff_model.rs`) implements `slint::Model` over a `Vec<T>` and applies the
`ViewUpdate` stream of a view:

- **Translation.** A snapshot replaces every row and emits one reset. Inside a diff batch each
  `VectorDiff` becomes one `RowChange`, applied to the vector and emitted to Slint before the next
  diff, so every notification indexes the rows as they are at that moment: `Set` is
  `Changed { row }`; `Insert`, `PushFront`, `PushBack` and a non-empty `Append` are
  `Added { index, count }`; `Remove`, `PopFront`, `PopBack` and `Truncate` are
  `Removed { index, count }` at the position before removal; `Clear` and `Reset` are `Reset`. A
  diff that changes nothing (an empty append, a pop on an empty model) emits nothing.
- **Relay.** `bind(model, view, map)` subscribes to a `View<S>` and converts each update with
  `map(S) -> T` on the UI thread. The subscription callback runs on the core runtime and only
  queues the raw update with `slint::invoke_from_event_loop`. The UI thread looks up the model
  through a thread-local relay table keyed by slot, because a Slint model is `Rc` and cannot cross
  threads. The returned `Binding` cancels the subscription and frees the slot when dropped, so a
  late update for a page that has gone is discarded.
- **Observers and patches.** `observe` gives a page the `RowChange`s of each update, which pages
  use to rebuild focus rows only when the row structure changes. `patch` and `patch_rows` edit rows
  in place (for example, attaching artwork that has arrived) and emit `Changed` for the edited rows
  only.
- **Tests.** Diff sequences are replayed against both the model and `eyeball-im`, comparing the
  resulting vector and the exact notifications, including a randomised replay.

One app owns the Linux profile and server registry from sign-in through browsing and playback.
Remote routes resolve asynchronously, and the router installs a page only while its navigation
request is current. The artwork facade exposes shared RGBA pixels decoded on the blocking pool
at slot size. Slint associates them with opaque keys scoped to the server, image path and slot
type. The transport bar reads `PlayerSession::snapshot()` in a rendering-notifier hook. A timer
samples the snapshot for timeline reporting even after the controls hide.

### 1.8.4 Build and packaging

| Platform | Core artifact | Notes |
|---|---|---|
| macOS | `aarch64-apple-darwin` (plus `x86_64` while Intel is supported) | App bundle with libmpv |
| iOS / iPadOS | `aarch64-apple-ios`, `aarch64-apple-ios-sim` | Static library for the Xcode project in `apple/Phone` ([part 8](8-phones-and-tablets.md#building-the-apps)) |
| tvOS | `aarch64-apple-tvos` and simulator | Tier 3 Rust target (not in `rustup target list`): pinned nightly with `-Zbuild-std` for this slice only (decision D11) |
| Android | `cdylib` for `arm64-v8a`, `armeabi-v7a`, `x86_64` via `cargo-ndk` | `GameActivity` shell; libmpv from the pinned mpv-android artifact, called through the NDK instead of its Kotlin wrapper |
| Windows | `x86_64` GNU or MSVC desktop executable | Portable zip with `libmpv-2.dll` and the URL registration script |
| Linux | Native GNU desktop executable | AppImage and Flatpak with libmpv |

The desktop packages link the system or supplied libmpv and bundle compatible runtime files as
described below.

### Desktop on Linux, Windows and macOS

| Platform | Data and logs | Caches | Downloads | System media controls |
|---|---|---|---|---|
| Linux | `$XDG_DATA_HOME/akaru-next` | `$XDG_CACHE_HOME/akaru-next` | `$XDG_DATA_HOME/akaru/downloads` | MPRIS |
| Windows | `%APPDATA%\Akaru` | `%LOCALAPPDATA%\Akaru` | `Videos\Akaru` | System Media Transport Controls |
| macOS | `~/Library/Application Support/Akaru` | `~/Library/Caches/Akaru` | `~/Movies/Akaru` | MediaPlayer Now Playing and Remote Command Center |

Linux falls back to `~/.local/share` and `~/.cache` for unset or relative XDG paths. The
desktop database and logs live under `interface` in the data directory. Extension records
use that database and sensitive fields use the platform secret store. The cache contains
artwork, frame captures and extracted player shaders. The embedded player ignores external
mpv configuration and scripts. External mpv progress uses Unix sockets on Linux and
macOS and a named pipe on Windows. The AniList callback listens on IPv4 loopback.

Linux prefers the Wayland video subsurface and uses the OpenGL underlay on X11 or when the
subsurface is unavailable. Windows and macOS use the underlay in Slint's winit OpenGL context.
When an OpenGL render context or a rendering notifier is unavailable, the software presenter
draws video in the Slint scene. The `--software` launch option also uses Slint's software renderer
when the system cannot open a FemtoVG window. The software path uses tinted overlays and
an SDR image. Compositor-controlled HDR is available on the supported Wayland subsurface.
The embedded player uses `hwdec=auto-safe` and OpenGL, and a separate mpv instance on
Windows uses the D3D11 context. macOS uses the system window frame and Command for primary
shortcuts.

Both video and music publish metadata, artwork, transport actions and seek capabilities
through the same now-playing models. System sleep inhibition follows active playback,
with display idle inhibition added for video. Desktop launches use a per-user instance
lock and forward supported `akaru://open` and `akaru://play` routes to the existing window.
Notifications inside the app are rendered by Slint. Native desktop alerts for completed
downloads and new episodes are still pending.

The [desktop packaging guide](../../packaging/README.md) covers the Windows portable zip,
macOS app bundle, and Linux AppImage and Flatpak. The Windows and macOS branches were
type-checked from Linux. No Windows or macOS machine was available to verify native
controls, playback, window behavior, HDR, keyrings, URL activation, or installation.
The macOS check uses stub C outputs for dependencies and does not link an Apple binary.

## 1.9 The interface

There is one interface, drawn by Slint, for desktop, phone and tablet.

### 1.9.1 Apple devices

**Minimum OS** (decision D2): macOS 15, iOS/iPadOS 18, tvOS 18. Satra 2 targets macOS 14 and
iOS 15.5, so this raises the floor.

**iPhone and iPad.** The form for a finger, films, the small window of the system, the lock screen,
notifications, links and the Liquid Glass of the player are in [part 8](8-phones-and-tablets.md).

**Mac.** The window keeps the frame of the system
([part 6, section 6.3.1](6-interface-and-experience.md#631-desktop)), and Command is the key for
shortcuts.

**Not built.** An app for Apple TV, Handoff, Core Spotlight, App Intents, widgets and a menu bar on
the Mac. They were planned in SwiftUI and need a new plan.

### 1.9.2 Slint on every device

**Shells.** One binary with four shells sharing one component library: Desktop, Phone, Tablet and
TV, each the layout of [part 6, section 6.3](6-interface-and-experience.md#63-shell-per-form-factor)
for its form factor. The form factor is resolved once at startup (and on window size class
changes on desktop) and is separate from the input mode. Desktop is never "TV by default" (Satra 2
sets `_forceTv` on desktop in `lib/utils/platform_detector.dart:80`).

**Renderer.** winit with the FemtoVG OpenGL renderer; the Skia renderer stays off on desktops (C++).
Phones and tablets draw with Skia ([part 8, section 8.5](8-phones-and-tablets.md#85-the-app-around-it)).
The Windows video composition spike (decision D4) evaluates FemtoVG's wgpu path.

**Virtualization.** Every list and grid is windowed: vertical grids as virtualized rows of cards,
horizontal rails as windowed models driven by viewport callbacks into `set_viewport`, with a
prefetch window of about one screen (Satra 2 realizes 5,000 px per rail on TV and desktop).

**Focus.** `akaru-focus` implements one spatial navigator in Rust: a logical focus graph of
sections, rows and items, per-row focus memory, explicit overrides only where needed, and a
geometric fallback from reported item rectangles. Arrow keys, D-pad, gamepad and remote input go
through one key router. It is tested headlessly with cases mined from
`test/widgets/tv_browse_rail_test.dart` and `test/focus/`.

**Effects.** After mpv draws a video frame, the OpenGL underlay and the Wayland EGL subsurface
copy the visible popup rectangles with padding, filter them at a quarter of the source width
and height, and composite the result into the video with rounded edges. The Wayland worker
uses the same pass before swapping its own video buffer, including on the 10-bit output path.
The pass runs only for visible popups and uses no CPU pixel readback. The UI supplies the
translucent tint, which also serves as the fallback.

Modals and drawers over the app UI use a snapshot blurred once when they open. Artwork
backdrops are blurred once per artwork. On Windows 11 the window background uses the system
Mica or Acrylic backdrop through DWM attributes. Linux follows the desktop's colour scheme
through the settings portal.

**Android shell.** A thin Java layer provides what only Views and Activities can: the
`SurfaceView` stack under the UI, PiP, display mode and frame-rate votes, audio focus, a
foreground service for streaming and downloads, `MediaSession`, and the Android TV Watch Next
provider. Everything else runs in Rust.

**Phase 0 gates for Slint** (decision D5): text input and IME on Android phones and TV, accessibility
through AccessKit on desktop and the state of Android accessibility support, D-pad focus on a
reference Android TV box, video layering under the Slint surface on every platform, and 120 Hz
scrolling with full artwork on reference hardware.

### 1.9.3 Shared design language

The visual language is Seanime's. Colours, type, shape, elevation, motion and iconography are
specified in [part 6, section 6.4](6-interface-and-experience.md#64-visual-language), generated
from one token file into `crates/akaru-ui/ui/generated`, and enforced: no literal colours, sizes or
durations outside the generated module (Satra 2 bypasses its own tokens with 123 hard-coded
durations and 211 literal `Colors.white/black`). Satra 2's palettes survive as
accent themes ([part 6, section 6.11](6-interface-and-experience.md#611-interface-settings)).

Only the dark scheme ships at first, but it is a theme parameter, not an assumption (decision
D16): components read semantic tokens, so a light scheme is new token values, not new components
([part 6, section 6.4.2](6-interface-and-experience.md#642-themes)).

### 1.9.4 UX concepts

The concepts (one title with every source, Today, instant play, seamless binge, Spotlight, Match
Inbox, hover previews, calm by default) are kept and placed inside the Seanime design in
[part 6, section 6.9](6-interface-and-experience.md#69-akarus-own-concepts-inside-the-seanime-frame).

## 1.10 Performance budgets

Each budget is measured in CI or on reference devices and gates releases.

| Metric | Budget |
|---|---|
| Cold start to interactive home from the local store | ≤ 300 ms on Apple silicon Macs, ≤ 600 ms on a mid-range Android phone, ≤ 1.2 s on a reference Android TV box |
| Server connection wait on startup | Never blocks the UI; at most 2 s before showing cached data with a reconnecting state |
| Navigation to a title page with cached data | Next frame |
| Time to first video frame | Local file ≤ 400 ms; LAN server direct play ≤ 900 ms; cached debrid ≤ 2.5 s; online HLS ≤ 2.5 s; healthy torrent ≤ 8 s |
| Scrolling | No dropped frames at 120 Hz on ProMotion devices and at 60 Hz on reference TV boxes with full artwork |
| Steady memory while browsing | ≤ 350 MB desktop, ≤ 200 MB TV (excluding mpv demuxer buffers) |
| Core to UI messages during steady playback | ≤ 10 per second |
| Idle CPU (paused or backgrounded) | No polling timers; event-driven only |
| Incremental rescan of 10,000 unchanged files | ≤ 1 s |
| Initial scan and match of 10,000 files | ≤ 20 s on an SSD |

## 1.11 Engineering conventions

- Rust edition 2024, no `rust-version` field, current stable toolchain (plus the pinned nightly
  for the tvOS slice only).
- Formatting through `rust-formatter`; imports grouped std, external, crate and merged to one
  `use` per crate.
- Dependencies written with full three-part versions, added with `cargo add` at their latest
  version, with only the features used and `default-features = false` when defaults pull more.
- Pure-Rust crates whenever one covers the need. libmpv (no Rust alternative) and platform SDKs
  are the expected exceptions; each further exception is recorded with its reason.
- `parking_lot` for locks; `ahash` only for maps keyed by internal data, never by network input.
- Error enums with specific, typed variants.
- No comments in code. Design lives in `docs/` and in this blueprint's successors.
- Swift: only for the tests in `apple/Phone/Tests`, in Swift 6 language mode.
- Slint: components small and single-purpose; tokens only from the design-system module.

## 1.12 Key crates

Versions are what crates.io listed on 2026-12-10, for orientation only. Each dependency is added
with `cargo add` at scaffold time, which picks the latest release then. Where crates.io lists only
a pre-release as newest, the latest stable line is used.

| Crate | Use | crates.io on 2026-12-10 | Pure Rust | Notes |
|---|---|---|---|---|
| `slint` | Interface | 1.19.1 | Yes, with FemtoVG | Skia renderer only on phones and tablets |
| `tokio`, `tokio-util` | Runtime, cancellation, task tracking | 1.54.1, 0.7.20 | Yes | |
| `reqwest` | HTTP client | 0.13.5 | Yes with rustls | `default-features = false` |
| `rustls` | TLS | 0.24 pre-release listed | Yes (ring provider uses some assembly) | Latest stable line; `ring`, not `aws-lc-rs` |
| `rustls-platform-verifier` | OS trust stores | 0.7.1 | Yes | |
| `hickory-resolver` | Optional DNS-over-HTTPS | 0.26.4 | Yes | |
| `governor` | Rate limiting | 0.10.4 | Yes | |
| `tokio-tungstenite` | WebSockets (Open Watch Party, Plex and Jellyfin events) | 0.30.0 | Yes with rustls | |
| `redb` | Store | 5.0.1 | Yes | Decision D1 |
| `postcard` | Record encoding | 2.0 pre-release listed | Yes | Stable 1.x line |
| `arc-swap` | Player snapshot cell | 1.9.5 | Yes | |
| `eyeball-im` | Observable lists and `VectorDiff` | 0.9.1 | Yes | |
| `cynic` | AniList GraphQL | 3.14.0 | Yes | Schema-checked queries |
| `librqbit` | Torrent engine | 9.1.0 | Yes | Features trimmed to rustls |
| `serde_bencode` | Torrent metadata helpers for extensions | 0.2.4 | Yes | |
| `boa_engine` | JavaScript extensions | 0.22.0 | Yes | Interpreter; iOS-safe |
| `wasmtime` | WebAssembly extensions | 52 release candidate listed | Yes | Cranelift; Pulley on iOS and tvOS |
| `oxc` (`oxc_parser`, `oxc_transformer`) | TypeScript transpile, extension analysis | 0.162.0 | Yes | |
| `scraper` | `LoadDoc` HTML and CSS selectors | 0.29.0 | Yes | |
| `aes`, `cbc`, `md-5` | `CryptoJS` shim | 0.9.4, 0.2.1, 0.11.0 | Yes | |
| `feed-rs` | RSS release feeds | 3.1.0 | Yes | |
| `m3u8-rs` | HLS fallback proxy | 6.0.1 | Yes | |
| `iroh` | Akaru Link | 1.7.0 | Yes (with the ring provider) | Default features disabled. Uses `tls-ring` |
| `spake2` | Pairing | 0.5.0-pre.0 | Yes | Key confirmation binds the exchange to the QUIC endpoint keys and invitation |
| `qrcode` | Pairing QR encoding | 0.15.0 | Yes | Slint renders the module matrix |
| `minisign-verify` | Index and package signatures | 0.3.1 | Yes | Signing in CI uses `minisign` |
| `ts-rs` | Extension typings from Rust types | 12.0.1 | Yes | |
| `notify`, `notify-debouncer-full` | Library watching | 9.0.0, 0.8.0 | Yes | |
| `ignore` | Library discovery and ignore files | 0.4.35 | Yes | |
| `rayon` | Scan parallelism | 1.12.0 | Yes | |
| `nucleo` | Spotlight matching | 0.5.0 | Yes | |
| `image`, `blake3` | Artwork decoding, resizing and cache keys | 0.25.10, 1.8.9 | Yes | The core hands RGBA pixels to the interface |
| `blake3` | Content hashes, move verification | 1.8.9 | Yes with the `pure` feature | |
| `zip` | `.satx` packages, CBZ | 9.9.0 | Yes | |
| `keyring` | Desktop secret stores | 4.2.0 | Yes with the D-Bus client in Rust | Phones and tablets use its stores for iOS and Android |
| `zbus` | Linux MPRIS2 media controls | 6.6.0 | Yes | Service on Tokio with explicit seek signals, navigation capabilities, and private-bus tests |
| `discord-rich-presence` | Discord IPC | 1.1.0 | Yes | |
| `chromiumoxide` | Optional headless-browser extensions | 0.9.1 | Yes | Decision D9 |
| `libmpv2-sys` | libmpv bindings | 4.0.1 | No: binds libmpv | Expected exception, no Rust alternative |
| `wayland-client` | Video subsurface on Linux | 0.31.15 | System backend needed | Must share the toolkit's `wl_display`, so it links the system libwayland |
| `windows` | Win32, DirectComposition, display modes | 0.101.0 | Yes (OS APIs) | |
| `jni`, `android-activity` | Android shell glue | 0.22.4, 0.6.1 | Yes | |
| `thiserror`, `tracing`, `serde`, `parking_lot`, `ahash`, `semver`, `regex` | Foundations | 2.0.21, 0.1.44, 1.0.230, 0.13.0, 0.8.17, 1.0.28, 1.13.2 | Yes | |
| `proptest` | Property tests | 1.12.0 | Yes | |

Considered and rejected: `rquickjs` and `deno_core` (C and C++ engines; JIT is not allowed on
iOS anyway), `anitomy` (wraps the C++ library), `rusqlite` (C, decision D1), `tantivy` (a
full-text engine is unnecessary for local data).
