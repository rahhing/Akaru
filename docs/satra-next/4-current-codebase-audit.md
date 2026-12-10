# Part 4: Current codebase audit

[Back to the blueprint index](README.md)

- [4.1 Scope and scale](#41-scope-and-scale)
- [4.2 Architecture](#42-architecture)
- [4.3 Playback and mpv](#43-playback-and-mpv)
- [4.4 Security and privacy](#44-security-and-privacy)
- [4.5 Data, caching and networking](#45-data-caching-and-networking)
- [4.6 UI and performance](#46-ui-and-performance)
- [4.7 Build, dependencies and tests](#47-build-dependencies-and-tests)
- [4.8 Hard-won behaviours to carry over](#48-hard-won-behaviours-to-carry-over)
- [4.9 Seanime weak spots not to copy](#49-seanime-weak-spots-not-to-copy)

Paths are relative to the repository root at `3a20f7dc1`. Severity: **High** (correctness,
security or a structural cost that compounds), **Medium**, **Low**. Every finding was checked
against the code; the highest-risk ones were re-read directly.

## 4.1 Scope and scale

| Measure | Value |
|---|---|
| Hand-written Dart in `lib/` | ~275k lines in 1,047 files (services 81k, screens 66k, widgets 51k) |
| Native code (Kotlin, Swift, C++) | ~89k lines |
| Tests | 725 files, ~245k lines; 0 golden tests, no `integration_test` |
| History | 4,150 commits since 2025-10-18; 2,491 subjects mention fix, crash, race, hang or leak |
| Highest churn | `video_player_screen.dart` 486 commits, `plex_client.dart` 287, `media_detail_screen.dart` 272, `video_controls` 244, `discover_screen.dart` 240, `main.dart` 235, `settings_service.dart` 237 |

The churn and fix ratios are the strongest signal: the code that changes most is the code where
logic and presentation are entangled.

## 4.2 Architecture

| ID | Sev | Finding | Evidence | Fix in Satra 3 |
|---|---|---|---|---|
| A1 | High | The playback state machine lives in a widget: one `State` with ~219 fields owns open, reload, EOF recovery, display matching, track application, live TV, Watch Together and PiP. Its static `activeGlobalKey` is read by the data layer | `lib/screens/video_player_screen.dart` (3,229 lines) plus 16 `part` files (10.5k lines total) declared as extensions on the same `State`; `:555`; read in `main.dart:1598`, `profile_session_screen.dart`, `main_screen.dart`, `base_library_tab.dart` | `PlayerSession` in the Rust core owns the state machine; UI renders a snapshot ([part 2, 2.12](2-core-subsystems.md#2122-the-rust-player-core)) |
| A2 | High | The title page is one `State` (~238 fields, 107 imports) handling TV, iOS, landscape-phone and desktop layouts; each of its 53 `setState`/`setStateIfMounted` calls rebuilds the whole page | `lib/screens/media_detail_screen.dart` (5,288 lines) `:361` onward, `:780-783`, `:3797`, `:5052` | Sectioned views with independent diffs ([part 1, 1.4](1-architecture-and-ffi.md#14-state-commands-and-views)) |
| A3 | High | Global singletons and static event buses: ~63 singletons, `SettingsService` used at 223 sites in 98 files, four static notifiers | `lib/services/settings_service.dart`, `lib/utils/watch_state_notifier.dart`, `lib/utils/deletion_notifier.dart` | Services constructed with dependencies inside scopes; typed `DomainEvent` bus |
| A4 | High | Business logic in `main.dart` and widgets: download auto-sync, connectivity triggers, sync-rule debouncing, the memory watchdog, profile teardown | `lib/main.dart:1279-1314, 1330-1420, 1572-1626`; `lib/screens/profile/profile_teardown.dart` (402 lines); business actions in `lib/widgets/media_context_menu.dart:1004-1973` | Core services; typed `MediaAction` |
| A5 | High | The backend abstraction leaks: one 86-member interface, ~100 backend-type branches outside the clients (`is PlexClient` 20×, `MediaBackend.plex` 51×), 101 direct client uses in UI code | `lib/media/media_server_client.dart:122`; e.g. `cached_playback_metadata_service.dart:30,59,126`, `media_detail_screen.dart:1868` | Capability traits returned as `Option<&dyn Trait>` ([part 2, 2.8](2-core-subsystems.md#28-media-servers)) |
| A6 | High | God objects: `PlexClient` (~190 methods; transcode decisions alone ~1,200 lines; 166 fix commits), the download manager and provider (4,531 + 2,879 lines with shared mutable key sets), `MultiServerManager` with 16 parallel per-server maps | `lib/services/plex_client.dart`; `lib/services/download_manager_service.dart:205-214`; `lib/services/multi_server_manager.dart:73-227` | Backend crates split by concern; `ServerSession` record; download engine with a persisted state machine |
| A7 | Medium | Ad-hoc concurrency: 863 `unawaited(`, 133 `Completer`s, 182 `Timer`s, generation counters checked after every await, 177 `catch (_)` | `lib/profiles/active_profile_binder.dart:272-495` and across `lib/` | Scopes with cancellation tokens and task trackers ([part 1, 1.3](1-architecture-and-ffi.md#13-runtime-and-concurrency-model)) |
| A8 | Medium | Platform branching sprawl: 580 `Platform.is`/`isTV`/`isDesktop` checks; desktop is "TV" by default, so callers must disambiguate, and desktop starts with the cursor hidden | `lib/utils/platform_detector.dart:80`; `lib/services/settings_service.dart:487-489`; `lib/focus/input_mode_tracker.dart:57,151-163` | Separate native frontends; form factor resolved once and kept apart from input mode |
| A9 | Medium | Startup waits for the slowest server: `awaitStartupBindSettle` has no cap when a network is present; metadata refresh is awaited before the shell appears; prefs are read about three times; a legacy migration runs on every launch | `lib/main.dart:1030-1036, 2158`; `lib/services/base_shared_preferences_service.dart:88-120` | Render from the store, connect in the background with a 2 s cap, one-time migrations |
| A10 | Low | Navigation is imperative: one generated route, 55 push and dialog call sites, 60 route constructions | `lib/navigation/profile_session_screen.dart:425-440` | Typed `Route` enum mapped to native navigation |

## 4.3 Playback and mpv

| ID | Sev | Finding | Evidence | Fix in Satra 3 |
|---|---|---|---|---|
| P1 | High | Every `time-pos` change crosses the platform channel unthrottled; Dart keeps one per 250 ms. Android adds a coroutine launch and a handler post per change. `demuxer-cache-state` maps are decoded on every change on desktop and Apple. The stats overlay polls 34 properties every 500 ms | `shared/apple/MpvPlayer/MpvPlayerCoreBase.swift:263-266`; `MpvPlayerCore.kt:513-514` (Android); `lib/mpv/player/player_base.dart:396-404, 529-536`; `performance_stats_service.dart:31,66,249-283` | Snapshot cell pulled on repaint; one stats snapshot |
| P2 | High | The player is implemented four times (Android 3,478 lines with 45 `@Volatile` fields, Apple 2,024 with 43 lock sites, Linux 7.7k, Windows 3.5k). Channel verbs differ (macOS 24, Android 21, iOS 18, Linux 13); only Windows and tvOS have contract tests; the error END_FILE hold exists twice; audio-device recovery exists only on Linux and Windows | `shared/mpv/mpv_player_common.h`; `MpvPlayerCoreBase.swift:308-322, 1397-1450`; `windows/runner/mpv/mpv_player_property_contract_test.cpp` | One Rust core; presenters behind one trait with one contract suite |
| P3 | Medium | Virtual properties (`hdr-enabled`, `dv-conversion-mode`, `content-frame-rate`, `tunneled-playback` and others) are intercepted by string inside `setProperty` on each platform; misspellings fail silently | `windows/runner/mpv/mpv_player.cpp:723`; `MpvPlayerCoreBase.swift:820-830`; `linux/runner/mpv/mpv_plugin.cc:1299`; `MpvPlayerCore.kt:2790` | Typed command enum |
| P4 | Medium | About 30 sequential awaited channel round-trips before `loadfile`, plus per-open stream tunings | `lib/screens/video_player_screen.dart:1896-2209`; `lib/screens/video_player/parts/playback_open.dart:804-870` | One `Open { media, profile }` |
| P5 | Medium | One static channel per backend; instance identity only on Android. An ownership timeout skips native dispose on desktop and Apple, so a core can leak or a late dispose can hit the wrong core | `lib/mpv/player/player_base.dart:283-299, 1657-1664`; `player_native.dart:153` | Explicit session handles |
| P6 | Medium | Windows destroys the host window while mpv's video output is still alive, then terminates mpv on a detached thread that can race process exit | `windows/runner/mpv/mpv_player.cpp:687-696` (order reversed in 048fb77c8) | Ordered teardown on a joined thread |
| P7 | Medium | Linux runs mpv wakeups and redraw scheduling on the GTK main thread (history: background-scroll stutter, Steam Deck freezes); teardown can block the main thread for 5 s and then leaks the session | `linux/runner/mpv/mpv_player.cc:916-975`; `mpv_plugin.cc:266-295`; commits e1082516e, c98add806 | Render thread in the presenter; condemn-and-restart policy |
| P8 | Medium | Synchronous `mpv_get_property` on event-delivery threads; on Apple this can block behind the main thread | `MpvPlayerCoreBase.swift:1575-1595, 1628-1631`; `mpv_player.cpp:976-981` | Asynchronous reads only on the event path |
| P9 | Medium | The Linux renderer uses the GLES path: `target-colorspace-hint` is inert, no compute shaders so no peak detection, no Dolby Vision handling, X11 refused, no `report_swap` | `linux/runner/mpv/mpv_player.cc:367-372, 436-455`; `mpv_plugin.cc:1025-1028` | Vulkan or libplacebo evaluation; X11 underlay; swap reporting |
| P10 | Medium | Scrub previews spin up a second mpv in an isolate with hard-coded event IDs, write JPEGs to disk per frame, decode on the CPU, and block up to 12 s uninterruptibly; hover previews use a third, Linux-only instance still named `com.plezy/hover_preview` | `lib/services/mpv_scrub_preview_source.dart:137-143, 168-297, 225-226`; `linux/runner/mpv/mpv_preview_plugin.cc:563-565` | One cancellable thumbnailer service |
| P11 | Medium | macOS PiP depends on the private `PIP.framework` | `macos/Runner/MpvPlayer/MpvPipController.swift:17-31` | Public AVKit, or no PiP on macOS |
| P12 | Low | Video geometry is pushed from a post-frame callback and applied natively on its own schedule, so video and UI cannot move atomically during resize | `lib/mpv/video.dart` `_scheduleVideoRectUpdate`; `linux/runner/mpv/wayland_video_surface.h:66-68` | Same-commit geometry; occlusion rectangles to the core |
| P13 | Low | Node payloads use JSON strings on Android and codec maps elsewhere: two decoders, two throttling behaviours | `lib/mpv/player/player_native.dart:157`; `mpv_node_decoder.dart` | One typed model |
| P14 | Low | No platform configures `video-sync`, `display-resample` or interpolation | grep across `linux/`, `windows/`, `shared/` | Exposed policy ([part 2, 2.12.5](2-core-subsystems.md#2125-frame-timing)) |
| P15 | Low | Playback depends on app-specific patches in a third party's mpv-build fork | `mpv-build.lock.json`; patches listed in [part 2, 2.12.1](2-core-subsystems.md#2121-what-stays) | Satra-owned fork of the build pipeline, tracking upstream |

## 4.4 Security and privacy

| ID | Sev | Finding | Evidence | Fix in Satra 3 |
|---|---|---|---|---|
| S1 | High | Anyone on the LAN can control the app through Companion Remote. The shared secret is derived only from identifiers that are public on the network (Jellyfin server ID from UDP 7359 and `/System/Info/Public`, user IDs from `/Users/Public`, Plex Home IDs known to every member). The host binds `0.0.0.0:48632` without TLS and is enabled by default on desktop | `lib/services/companion_remote/remote_auth_service.dart:34-108`; `companion_remote_peer_service.dart:262-270`; `lib/services/settings_service.dart:1043-1046` | Off by default; SPAKE2 or QR pairing; pinned device keys; carried over Satra Link |
| S2 | High | The fork sends tracker OAuth codes and tokens, and Discord artwork from private servers, through upstream Plezy's server; `plezy.app` is a trusted host | `lib/services/satra_server.dart:4` (`ice.plezy.app`); `oauth_proxy_client.dart:23`; `discord_rpc_service.dart:60`; `lib/utils/certificate_trust.dart:37` | Serverless auth flows; one minimal Satra-owned relay for Trakt only; public artwork URLs |
| S3 | High | Secrets are not in OS secure storage. The vault's AES key sits in SharedPreferences next to the data it protects (the code calls it "obfuscation-at-rest"); tracker OAuth sessions and the Seerr cookie are plain JSON in prefs | `lib/services/credential_vault.dart:13-18`; `lib/services/trackers/tracker_account_store.dart:43-46`; `seerr_session_store.dart:45` | `SecretStore` on Keychain, Keystore, Credential Manager, Secret Service |
| S4 | High | Server tokens are embedded in download URLs persisted by a third-party plugin and quoted in Android error text | `plex_playback_mapper.dart:89`; `jellyfin_client/parts/playback.dart:219`; `download_manager_service.dart:2722-2731` | Header auth; signing at request time; redaction |
| S5 | Medium | The Plex connection race probes HTTP LAN fallbacks with `X-Plex-Token` before any identity check, so a host at the same private address on a foreign network receives the token | `lib/services/plex_auth_service.dart:535, 707-709`; `plex_client.dart:817` | Identity first, token second |
| S6 | Medium | Jellyfin endpoints are chosen by latency alone and bare hosts try `http:8096` first, so a server reachable both ways can be saved as HTTP | `lib/services/jellyfin_endpoint_discovery.dart:405-416, 478-489` | HTTPS preferred over latency |
| S7 | Medium | The Trakt client secret is compiled into the app | `lib/services/trackers/trakt/trakt_constants.dart:14` | Token exchange relay (decision D6) |
| S8 | Medium | Private and undocumented Apple APIs: `CABackdropLayer` filter rewriting, KVC `allowsGroupBlending`, `CAFilter` via `NSClassFromString`, the private PiP framework | `ios/Runner/IOSGlassSurfacePlugin.swift:14-38, 259-298`; `macos/Runner/WindowUtilsPlugin.swift:184`; P11 | Public APIs and system materials only |
| S9 | Low | Watch Together sends server and item IDs, file names and sizes to public third-party relays | `lib/watch_together/` descriptor (`media_descriptor.dart:43-196`) | Privacy-minimal descriptor option |
| S10 | Low | The ID mapping dataset is downloaded from a personal repository with no hash or signature | `lib/services/trackers/anime_mappings_store.dart:28, 119-211` | Signed dataset |
| S11 | Low | The local profile PIN is `sha256(fixedSalt:pin)` over four digits; it is documented as a UI lock only | `lib/profiles/profile.dart:198-207` | Keep as a UI lock, stated as such; Keychain-gated on Apple |
| S12 | Low | Companion Remote never detects a dead client (zero pong timeout); play and pause both send Space | `companion_remote_peer_service.dart:178-180`; `companion_remote_receiver.dart:83-88` | Heartbeats; explicit commands |

## 4.5 Data, caching and networking

| ID | Sev | Finding | Evidence | Fix in Satra 3 |
|---|---|---|---|---|
| D1 | High | `ApiCache` has no TTL or size cap, keys ignore query shape, it doubles as the durable offline store through pinned rows, and library events never invalidate it. Four Plex query shapes write the same key, compensated by sniffing for "thin" rows | `lib/database/tables.dart:3-22`; `lib/services/plex_client.dart:1270, 1859, 2035, 2112, 2004-2011` | Separate query-aware HTTP cache with TTL and byte budget; normalized offline tables |
| D2 | Medium | `ApiCache.get` and `put` spawn a new isolate on every call and copy the whole map; JSON-to-model mapping runs on the UI isolate | `lib/services/api_cache.dart:125, 138, 143` | Decoding on core worker threads; UI never parses |
| D3 | Medium | Download status is persisted as an enum ordinal and read back with `values[row.status]` at five sites; reordering corrupts rows and unknown values throw | `lib/services/download_manager_service.dart:1173, 1192, 1274, 1563`; `lib/providers/download_provider.dart:444` | String discriminants |
| D4 | Medium | App-level download retries restart from zero, deleting the partial file | `download_manager_service.dart:1930-1940, 2322-2328` | Range resume across retries |
| D5 | Medium | Offline conflicts: local always wins and the server's last-viewed time is never compared; tracker replays lose the real watch time | `lib/services/watch_state_resolver.dart:59-78`; `lib/services/trackers/tracker_coordinator.dart:640` | Operation log with `occurred_at` |
| D6 | Medium | SharedPreferences used as a database: 148 fixed keys plus unbounded runtime keys, whole-blob rewrites for the tracker queue, play history and scoped player prefs; desktop prefs plugins vendored to get atomic writes | `lib/services/storage_service.dart:27-33`; `tracker_write_queue.dart:186-222`; `local_playback_history.dart:43-46`; `packages/shared_preferences_*` | Typed tables in the store; one settings record per group |
| D7 | Medium | N+1 requests: one per Jellyfin BoxSet, unbounded fan-out in `findByExternalIds`, one `fetchItem` per movie in the offline pull | `jellyfin_client/parts/collections.dart:74-100`; `browse.dart:1750-1762`; `offline_watch_sync_service.dart:968-1000` | Batched queries with bounded concurrency |
| D8 | Medium | No proactive rate limiting: AniList handled only after 429; Trakt ratings fetch whole lists; mapped progress fetches every descendant per write | `anilist_client.dart:661-667`; `trakt_client.dart:78-80`; `anime_episode_progress_resolver.dart:84` | `governor` buckets; incremental snapshots |
| D9 | Medium | Download progress notifies listeners and logs on every event, rebuilding UI widely | `lib/providers/download_provider.dart:590-631` | Progress coalesced to 4 Hz per item |
| D10 | Medium | Two capability systems (`ServerCapabilities` and 26 dialect flags) overlap; server version is parsed but never used | `lib/media/server_capabilities.dart`; `lib/media/media_browser_dialect.dart`; `jellyfin_endpoint_discovery.dart:160` | `ServerProfile` with negotiated features |
| D11 | Medium | Logic duplicated per backend: playback initialization, external subtitle building, ID lookup, cache key formats, query translation, and tracker refresh and 429 handling copied four times | `plex_client.dart:4093` vs `jellyfin_client/parts/playback.dart:657`; `library_query_translator.dart:55, 179` | Shared core logic; shared tracker middleware |
| D12 | Low | Untyped errors: 28 `throw Exception(`, `MediaServerHttpErrorType.unknown`, `Exception('No working connection found')` | `lib/exceptions/media_server_exceptions.dart:49`; `multi_server_manager.dart:490` | Error enums |
| D13 | Low | Retries without backoff that stack across layers | `lib/utils/media_server_retry.dart` | One retry policy under a deadline |
| D14 | Low | Unbounded in-memory maps (tracker ID resolver, catalog matcher, Discord poster cache, the vault's plaintext map) | `tracker_id_resolver.dart:87`; `catalog_library_matcher.dart:28`; `discord_rpc_service.dart:66`; `credential_vault.dart:25` | Bounded LRUs |
| D15 | Low | Offline mode is dead code: `setOfflineMode` is never called, leaving about 34 unreachable branches | `lib/providers/offline_mode_provider.dart` and call sites | Offline is the default rendering path |
| D16 | Low | Filename sanitizing does not truncate or handle Windows reserved names | `lib/services/download_storage_service.dart:314-322` | Full sanitizer |
| D17 | Low | Unused server code: `/relay`, `/logs` and the relay protocol codegen are dead for this client | `server/main.go`; `relay_protocol.json` | Retire |

## 4.6 UI and performance

| ID | Sev | Finding | Evidence | Fix in Satra 3 |
|---|---|---|---|---|
| U1 | High | Focus and D-pad navigation are hand-wired: 636 directional callbacks, 244 `FocusNode`s, 282 `requestFocus`, global KeyUp suppressors; 183 `fix(tv|tvos|focus)` commits | `lib/focus/` (24 files); `lib/focus/dpad_navigator.dart:79-205` | Native focus engines on Apple; one Rust spatial navigator for Slint |
| U2 | Medium | Per-frame blur on scroll: a full-viewport σ35 `ImageFiltered` and a `ShaderMask` rebuilt on every scroll tick without a repaint boundary; full-window σ42 and σ70 blurs during crossfades; `BackdropFilter` glass over scrolling content | `lib/screens/discover_screen.dart:2076-2112`; `lib/widgets/artwork_atmosphere.dart:225`; `spotlight_artwork.dart:34`; `toolbar_scrim.dart:40` | Blurred backdrops computed once per artwork; system materials on Apple; Mica on Windows |
| U3 | Medium | Hidden tabs still lay out and rebuild under `Offstage`; whole-provider watches rebuild entire screens; every card registers a lifecycle observer and a listener on the singleton preview controller | `lib/widgets/retained_tab_view.dart:17-24`; `discover_screen.dart:155-156`; `libraries_screen.dart:924, 930`; `media_card_artwork.dart:42-46, 67-73` | Fine-grained views; inactive screens unsubscribed |
| U4 | Medium | Non-virtualized lists: every episode, cast member, extra and related hub is built at once; queues use `shrinkWrap`; 31 `shrinkWrap: true` sites despite a configured lint; 5,000 px prefetch per rail | `media_detail_screen.dart:2956-2961, 3570-3760`; `screens/music/queue_sheet.dart:194-196`; `hub_section.dart:692-694` | Virtualized everything; one screen of prefetch |
| U5 | Medium | Image memory: a 1.5× supersample decodes 2.25× the displayed pixels (posters up to ~12 MB each on 4K); an RSS watchdog clears the whole image cache past a threshold, causing refetch storms | `lib/utils/media_image_helper.dart:76, 365`; `lib/main.dart:1279-1314` | Byte-bounded LRU with high-water trimming; decode at slot size |
| U6 | Medium | Side effects during build: cache clears and system shelf mutations inside a `Selector` builder; measurement and focus scheduled from builders | `lib/navigation/profile_session_screen.dart:146`; `main_screen.dart:1883, 1929, 2049`; `media_detail_screen.dart:3550` | Pure views; effects in the core |
| U7 | Medium | Native look emulated through hacks: a Flutter tab bar and an embedded `UITabBarController`, traffic-light repositioning with 80 px padding at 20 sites, titlebar click forwarding, fake 2× scaling on Apple TV, an 855-line virtual keyboard, wheel-scroll smoothing | `lib/widgets/mobile_glass_tab_bar.dart`; `ios/Runner/IOSGlassSurfacePlugin.swift:608-1017`; `macos/Runner/WindowUtilsPlugin.swift:505-560`; `lib/utils/desktop_window_padding.dart`; `lib/main.dart:1790-1885` | Native controls, chrome, scrolling and keyboards |
| U8 | Medium | Accessibility gaps: Reduce Transparency and Bold Text are never read; high contrast checked in three places; the semantics tree is switched off when no assistive service is detected because it is expensive | `lib/services/assistive_technology_service.dart`; grep for `reduceTransparency` and `boldTextOf` returns nothing | Native accessibility |
| U9 | Low | Design tokens bypassed: 123 hard-coded durations, 211 literal `Colors.white/black`, 120 literal font sizes, 36 literal radii | across `lib/screens`, `lib/widgets` | Tokens enforced by the component libraries |
| U10 | Low | Font and doc drift: Go Noto (14.7 MB) and Hangul (2 MB) bundled; Inter bundled but unused; the design doc says Inter while the theme uses Plus Jakarta Sans | `lib/theme/mono_theme.dart:269`; `docs/visual-redesign.md`; `lib/main.dart:948` | System fonts on Apple; subset fonts on Slint |
| U11 | Low | Hover video previews only work on Linux; other desktops silently keep the poster | `lib/services/hover_preview_controller.dart:21`; `media_card_artwork.dart:85` | Thumbnailer service on every desktop |

## 4.7 Build, dependencies and tests

| ID | Sev | Finding | Evidence | Fix in Satra 3 |
|---|---|---|---|---|
| B1 | High | Engine forks: tvOS uses a custom engine tarball built outside `flutter build` with no build job; Windows needs a patched DirectComposition engine that `flutter upgrade` silently reverts; Linux arm64 releases build on Flutter `master`; the Linux vsync patch mirrors a private struct layout pinned to one engine binary | `tvos/engine.version`, `tvos/scripts/fetch_engine.sh`, `xcode_appletv.sh` (702 lines); `windows/tool/install-patched-engine.ps1`; `.github/workflows/build.yml:653-655`; `linux/runner/vsync/pinned_engine_layout.h` | No Flutter; native toolchains only |
| B2 | Medium | Git-pinned forks and vendored packages: `background_downloader` (nine documented patches), `auto_updater` (plus three overrides), `connectivity_plus`, `os_media_controls`; four vendored packages (~6k lines); six hand-ported tvOS plugins (3,372 lines) | `pubspec.yaml`; `packages/`; `tvos/Runner/Plugins` | Platform APIs and pure-Rust crates |
| B3 | Medium | Toolchain held back: the Dart floor is stuck at 3.12 because freezed 3 emits code 3.13 rejects | `pubspec.yaml:6-9` | Not applicable after the rewrite |
| B4 | Medium | Codegen burden: freezed, json_serializable, drift and slang generate ~160k lines | `scripts/codegen.sh`; `lib/database/app_database.g.dart` (11.5k lines) | `serde` derives and UniFFI; one i18n generator |
| B5 | Medium | Test gaps: no golden tests and no integration tests; 39 Maestro flows never run in CI; lint thresholds lax (cyclomatic complexity 70) and their rules never run in CI; CI jobs have no timeouts | `test/`; `.maestro/`; `analysis_options.yaml`; `scripts/ci_checks.sh:127-148`; `.github/workflows/ci.yml` | Snapshot tests, XCUITest flows, player and extension contract suites, performance gates |
| B6 | Low | Leftover fork naming and infrastructure (`com.plezy/hover_preview`, `ice.plezy.app`) | see P10 and S2 | Clean namespace |

## 4.8 Hard-won behaviours to carry over

Satra 2's tests are the specification for Satra 3. Each item below becomes a fixture-driven test
before its code is written.

**Playback**

- `ytdl=no` before `mpv_initialize` (tokenized URLs would otherwise reach yt-dlp's argv).
- Deliver the log lines explaining a failed open before the END_FILE event, bounded (#2513).
- Treat mpv node payloads as untrusted: bound depth, entries and bytes; sanitize UTF-8.
- Set doubles typed, never formatted; establish the C numeric locale process-wide.
- `audio-fallback-to-null` with a per-outage recovery budget and debounced device changes.
- Tag events with `playlist_entry_id`; keep multi-part timeline offsets and the outgoing position
  for gapless finalization; `keep-open=yes`.
- Spurious-EOF recovery for dead network streams (#1520) and the completion-latch tolerance.
- Bundled Noto and Hangul fonts for libass; `sub-video-rect-aspect` under ambient lighting.
- Android: switch the display before the decoder opens (hold at `on_preloaded`, #2998) and refresh
  the decoder afterwards; `vo=mediacodec` for hardware decode and never `gpu-next` under it
  (Tegra, #2010); `gpu-next` per file only for software Dolby Vision reshaping; react to
  `vo-format-rejected`; `ndk_codec=0` (#2427), `async=1` on API 31+ (#2361); decoder operating
  rate scaled with speed; Surface handoffs in place and a placeholder Surface through teardown;
  OSD plane fills the letterbox (#2163, #2287) except the Amlogic Dolby Vision quirk (#2926); wait
  400 ms after HDR exit before restoring the refresh rate (#2172); hanging writes condemn the
  session, slow reads do not; demuxer budget shrinks under memory pressure.
- Apple: `avfoundation-presentation=host` (#1776, #2823); zoom by layer transform to keep HDR and
  Dolby Vision passthrough; EDR only when peak luminance exceeds SDR; nominal refresh rounding on
  tvOS; only critical properties delivered while hidden, with the rest replayed on return; hide
  the layer on occlusion and sleep; flush queued audio on speed changes.
- Windows: disabled host window with pointer forwarding; `target-contrast=inf` (#2803); the
  Adreno tone-mapping workaround; CCD-level restore of display mode and HDR state.
- Linux: no first present before mpv has a frame; never render with an unacknowledged frame; swap
  interval 0; render off the main thread (#2057); never hand the Wayland display to VAAPI on a
  software GL renderer (#1963); plane depth 10-bit, then fp16, then 8-bit with
  `MPV_RENDER_PARAM_DEPTH`; colour description from source metadata only.

**Servers**

- Plex: a single `stopped` timeline does not mark watched; offline, external-player and sibling
  paths need an explicit scrobble; double scrobbles inflate `viewCount` (#1740); a
  `terminationCode` stops the heartbeat except on the final stop (#1916); both `Guid` arrays and
  legacy scalar guids (HAMA, thetvdb, #1788); `/library/all?guid=` is a prefix match with commas
  as OR, and title lookups need `/hubs/search` (#2098); 4K and HD copies are distinct (#1754);
  embedded subtitle streams return 501; never request upscaled images (#1975); HEVC transcodes need
  fMP4 and PMS 1.43 has no AV1 encoder (#1859); timeline time never exceeds duration; close tuners
  on a dropped tune (#2394); downloads one at a time; identity check before sending a token to a
  failover candidate.
- Jellyfin and Emby: the 26 dialect differences; Emby lyrics start an FFmpeg transcode; Emby
  returns 404 for media segments; Emby needs explicit `Fields` for `LastPlayedDate` and merged
  versions (#2474); Emby `LibraryChanged` needs a capabilities POST; 10.11 ignores
  `AnyProviderIdEquals`; a stale played row pins Continue Watching (#1812); always close
  `liveStreamId`; 404 means absent; reject redirects that change host or downgrade from HTTPS.
- Networking: tier holding in the endpoint race; Happy Eyeballs timings; failover on GET only and
  never on 4xx; OS connectivity "none" treated as possibly online (#2505); Android user CAs loaded
  before any client (#2339).

**Downloads, offline and persistence**

- The MD5 filename tag is permanent; delete the partial file before enqueueing; SAF tasks must be
  pausable (#2556); mark downloading before a native resume; relative task paths; resume stacked
  parts at the first missing part; 403 and DNS failures are permanent; a full disk halts the queue;
  strip `api_key` from artwork keys; remove private Plex fields when metadata moves to an ownerless
  download.
- Per-backend replay; a watch mark supersedes progress; deletes checked against the revision;
  auto-delete skips in-progress and playing items and releases only the current profile's
  ownership.
- Never regenerate an unreadable vault key (#1732); desktop database moves across volumes with WAL
  cleanup (#1022).

**Trackers and catalog**

- Split cours, unmapped seasons, AniDB specials, AniDB from HAMA only in season 1; rewatch
  handling; unwatch never deletes (#2424); MAL needs PKCE `plain`; Simkl's 20-second lock and
  V1/V2 client choice; Trakt 409 counts as success; MDBList routes need trailing slashes; catalog
  keys are namespaced.

**Contracts users depend on**

- The `satra://` deep-link grammar (`lib/services/deep_links/deep_link.dart:10-27`).
- Watch Together descriptor cleanup (bidi and control characters stripped).
- Settings export and import with its allowlist.
- On macOS: `/Applications/Satra.app`, bundle ID `com.satra.app`, the Satra icon sources and
  resource names, as required by `AGENTS.md`.

## 4.9 Seanime weak spots not to copy

The Seanime reference is a feature map, not an implementation template. These are the parts the
rewrite deliberately does differently.

| Seanime | Satra 3 |
|---|---|
| Extension promises resolved on another goroutine, observed by a 10 ms polling loop; no execution timeout; per-VM fetch goroutines never closed | Job executor driven by the async runtime; deadlines and limits; isolates owned by scopes |
| Extension `fetch` skips TLS verification and impersonates a browser TLS fingerprint; provider extensions have unrestricted network access; `ChromeDP` ignores the plugin allowlist and strict mode | TLS always verified; SSRF guard; headless browser opt-in per extension |
| No signature or integrity check on manifests or payloads; plain HTTP allowed; unbounded reads; any differing version counts as an update; every payload re-downloaded every 12 hours | Signed index; pinned hashes; HTTPS only; size caps; semver; conditional requests |
| Hook and UI callbacks serialized to source text and recompiled, losing closures; hooks bound by reflection; user config injected by string replacement into source; typings disagree with the runtime | Real closures; typed hook registry; typed config (string substitution only in compat mode); typings generated from Rust |
| Whole collections stored as JSON blobs; critical state (permission grants, user configs, enable flags, watch history) in JSON cache files | Typed tables; grants and configs in the store, secrets in the keychain |
| Primary metadata from an internal Seanime service behind an obfuscated URL; trackers hidden as XOR-obfuscated strings | Public sources and Satra's own signed dataset; everything configurable and visible |
| Scanner: matching rules in a map (random order), ignore rule that never matches, dedupe map never written, watcher misses new folders | Ordered rules, tested ignore files, per-file persistence, recursive watching |
| Torrent stream always served as `video/mp4`; HLS rewrite proxy needed because the player is a browser | Direct stream callbacks into mpv; headers as mpv options; proxy only as a fallback |
| A web UI in Electron, with a sidecar server polled every 500 ms until ready | Native frontends over an in-process core |
