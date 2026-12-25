# iOS and iPadOS app, milestone 1

Status: milestone 1 on branch `ios/app`
Date: 2026-12-21

The first native Akaru app for iPhone and iPad. SwiftUI draws every page; the Rust core in
`crates/akaru-ffi` owns state, persistence, server sessions, catalog views and playback decisions
([part 1, 1.6 to 1.9.1](1-architecture-and-ffi.md)). The Slint app under `crates/akaru-ui/ui/`
is the reference for each page, and [part 6](6-interface-and-experience.md) sets the shell per
form factor.

This SwiftUI app and the shared interface on phones ([part 8](8-phones-and-tablets.md)) exist side
by side until the owner has chosen between them.

## Layout

| Path | What it holds |
|---|---|
| `apple/Akaru/project.yml` | XcodeGen spec for the app target (`app.akaru.ios`, iOS 18, Swift 6, strict concurrency). The generated `.xcodeproj` and `Info.plist` are not committed. |
| `apple/Akaru/Sources/Application.swift` | App entry, `Session` (the `@Observable` model over the core), first run and the profile picker. |
| `apple/Akaru/Sources/Shell.swift` | iPhone tab bar and iPad rail shell, the per-tab navigation stack, Home (spotlight, rails, Aired Recently), the source menu, the `viewportWidth` environment value used for breakpoints. |
| `apple/Akaru/Sources/Catalog.swift` | `ImageLoader` actor, `Art` view, `Feed` (collection and paging subscriptions), poster `Cover`, `GridShelf`. |
| `apple/Akaru/Sources/Browse.swift` | Libraries, server libraries, library grids, Search / Spotlight. |
| `apple/Akaru/Sources/Details.swift` | Title page: banner, actions, overview, seasons, episodes. |
| `apple/Akaru/Sources/Playback.swift` | `Playback` (prepared session into `MPVPlayer`, progress back to the core, multipart sequencing) and the `Cinema` full-screen player. |
| `apple/Akaru/Sources/Servers.swift` | Media server list, reconnect, sign-in sheet (Plex, Jellyfin, Emby). |
| `apple/Akaru/Sources/Preferences.swift` | Settings backed by `ProfileSettings`, including theme presets. |
| `apple/Akaru/Sources/Keychain.swift` | `PlatformServices` implementation: core secrets in the Keychain. |
| `apple/Packages/AkaruKit` | UniFFI Swift bindings plus `AkaruKit.xcframework` (arm64 device and arm64 simulator slices). Both are build outputs and gitignored. |
| `apple/Packages/AkaruUI` | The design system ([ios-design-system.md](ios-design-system.md)). |
| `apple/Packages/AkaruPlayer` | mpv player on MPVKit with the Akaru player chrome. |

### Shells

- **iPhone:** the native tab bar with Home, Libraries, Search and Settings. Each
  tab owns a `NavigationStack`; the title page, library grids and the server list push onto it.
  Home floats a 56 pt bar over the hero with the Akaru mark, source menu, Search and profile
  button. The bar gains an opaque background as the rails scroll underneath.
- **iPad:** `IconRail` remains beside the page. At 1024 pt and wider, `TopMenu` also shows the
  available destinations (6.3.2, screenshot 20).
- **Breakpoints** follow Seanime's viewport widths, not the content width beside the rail: poster
  rails use 200 pt cards below 768 pt and 250 pt from 768 pt (6.5.6), Aired Recently shows one
  episode card per view below 768 pt, and grids take their column count from 6.5.7.
- **Spotlight:** Home uses AkaruUI `HeroBanner` in editorial mode with core-decoded artwork.
  Below 600 pt it stacks the cover, title, genres, score and episode row, synopsis and button,
  with up to three lines of synopsis. The active slide loads its overview through
  `spotlight_overview`, which uses the server cache and can resolve an episode’s parent series.

### Data flow

- `Session` starts the core with `Akaru.start` and the Keychain platform services, loads profiles
  and settings, shows the picker at startup for multiple profiles or a locked profile,
  calls `restore_servers` after profile selection, and picks the catalog: the profile's servers, or the
  core's synthetic catalog (`Akaru.synthetic()`) as the demo library when none is connected.
- `Feed` subscribes to a `CollectionView` with `subscribe` and `subscribe_paging`, applies
  `CardDiff`s, reports the visible range with `set_viewport` and asks for pages with `load_more`.
  The core fetches further pages as the reported viewport nears the end; a "Load more" button
  is the fallback after a failed page.
- Artwork goes through the core's `artwork` call (sized per slot: poster, hero, still). The
  `ImageLoader` actor decodes with ImageIO off the main actor and keeps `CGImage`s in an
  `NSCache` costed by `bytesPerRow × height` (72 MB).
- Title actions come from `actions(key)` and run with `perform(action)`; Mark watched and
  Mark unwatched use them from the title page and the poster context menu.
- Playback: `prepare_playback(key, options)` returns a `PlaybackSession`; its `PlaybackSource`
  parts become `PlayerLoadRequest`s with headers, start position (the core's resume point),
  external subtitles on the same origin and cue markers. `MPVPlayer.onProgress` events map to
  `PlaybackEvent`s and go back through `PlaybackSession.report`, serialised per session.
  Profile player settings (speed, volume, audio and subtitle language, subtitle scale) apply on
  start. The first file-loaded event starts reporting. Each part converts seconds to milliseconds
  and adds its timeline offset. The core retains the full duration for multipart and offset streams.
  Completion and manual close each end a session once.

## Commands

```sh
scripts/apple/run-ios-sim.sh                                   # build AkaruKit, generate the project, build, install and launch on an iPhone simulator
AKARU_DEVICE=ipad scripts/apple/run-ios-sim.sh                 # the same on an iPad simulator
AKARU_SIMULATOR=<udid> scripts/apple/run-ios-sim.sh            # a specific simulator
scripts/apple/build-akarukit.sh                                # only the Rust static libraries, bindings and xcframework
scripts/apple/check-ios.sh                                     # clippy for the iOS targets
python3 -I scripts/apple/media-server-fixture.py --kind jellyfin --port 18186
python3 -I scripts/apple/media-server-fixture.py --kind emby --port 18187
```

`run-ios-sim.sh` uses a booted simulator of the requested family, otherwise boots the first
available one. Set `AKARU_INSTALL_ONLY=1` to leave the launch to an external device runner.
It needs Xcode, XcodeGen, Homebrew `mpv` (for the host build of the bindings
generator) and the Rust iOS targets. Host `cargo test --workspace` needs
`AKARU_MPV_LIB_DIR=$(brew --prefix mpv)/lib`, as `build-akarukit.sh` sets, so `akaru-player`
can link libmpv.

The fixture server answers the Jellyfin and Emby endpoints the app touches (public info, Quick
Connect, password sign-in, views, resume, latest, paged items, search, images, playback info, a
direct stream of the bundled demo clip and session reports) and prints each request, including
reported positions. Sign in with `http://127.0.0.1:18186` (Jellyfin) or `:18187` (Emby) and
"Allow HTTP on local networks"; any user name and password work.

## Verification

Run on iPhone 18 Pro and iPad Pro 11-inch (M5) simulators, iOS 27.2. Screenshots are in
`ios-shots/app/NN-surface.png` (iPhone) and `NN-surface-ipad.png` (iPad).

| Surface | Synthetic catalog | Fixture server | Notes |
|---|---|---|---|
| First run, create and switch profiles (01, 02) | yes | | A second profile was created and switched to and back on iPad. |
| Settings persisted through the core (11, 12) | yes | | Theme changed to Plum, saved, survived an app relaunch. |
| Plex sign-in (13) | | plex.tv | The PIN is created on plex.tv, Safari opens the auth page, the sheet polls. Finishing needs a Plex account, which was not used. |
| Jellyfin Quick Connect (15) | | yes | Code shown, poll, connected. |
| Emby password (14) | | yes | Connected. |
| Server list, reconnect on launch (05, 19) | | yes | After a rebuild and relaunch `restore_servers` brought both servers back online. |
| Home: spotlight, Continue Watching, rails (03, 17) | yes | yes | Aired Recently (04) from the synthetic catalog. Per-server Home through the source menu. |
| Libraries and grids with paging (06, 07) | yes | yes | Both grids kept filling while scrolling: the synthetic grid well past its first 24-card page, the server grid past its first 36 items. |
| Title page, actions, mark watched (08) | yes | yes | Mark watched toggled to Mark unwatched and back through `perform`. |
| Search / Spotlight (09, 18) | yes | yes | Per-server results with a source filter. |
| Player, progress, resume (10, 16) | yes | yes | The fixture received a start at 1.200 s and one stop at 5.958 s. A separate pause and resume run stopped at 2.208 s on manual close. |
| Wide iPad navigation (20) | | yes | Rotating from 834 to 1210 pt revealed the top menu. Libraries opened from it. |

A fresh iPhone 17e simulator profile also completed Jellyfin Quick Connect, restored the fixture
on relaunch and retained the Plum theme. Jellyfin and Emby checks used local fixtures. Plex
verification ended at the browser authorization page. Real multipart playback, streamed subtitle
selection and long-running periodic reports still need representative media.

## What the FFI gained

All in `crates/akaru-ffi`, following its existing patterns:

- `Akaru::rename_profile(name)`, `Akaru::set_profile_pin(pin)` and
  `Akaru::finish_profile_setup()` for first run, returning `Profile` or `ProfileError`.
- `Akaru::search_server(server, query) -> Vec<Card>` with the typed `ServerSearchError`.
- `Akaru::spotlight_overview(key) -> Option<String>` for the visible slide.
- arm64 iOS and simulator static libraries wrapped as `AkaruKit.xcframework`, and the Swift
  bindings test (`tests/swift_bindings.rs`) checking the new exports.

Everything else the app uses already existed: `start`, `synthetic`, profiles, `settings` and
`set_settings`, `restore_servers`, `reconnect_servers`, the sign-in state machine
(`start_plex_sign_in`, `start_quick_connect`, `sign_in_with_password`, `poll_sign_in`,
`select_plex_server`, `cancel_sign_in`), `home`, `server_home`, `server_libraries`,
`server_library`, `server_title`, `library`, `spotlight`, collection and paging subscriptions,
`actions` and `perform`, `artwork`, and `prepare_playback` with `PlaybackSession.report`.

## Gaps for milestone 2

Against the desktop app:

| Area | State on iOS |
|---|---|
| Anime tracking (AniList and trackers) | Not exposed through the FFI; no sign-in, lists or progress sync. |
| Torrent and debrid streaming | The engine builds for iOS ([ios-build.md](ios-build.md)) but has no FFI surface or UI. |
| Online streaming providers and extensions | No extension runtime, marketplace or provider UI. |
| Downloads and offline | No download queue or offline playback. |
| Reader (manga, novels, books) | Not started. |
| Music | Not started. |
| Live TV and DVR | Not started. |
| Seerr requests | Not started. |
| Schedule | Not started; the phone tab bar's Schedule slot (6.3.3) is not shown. |
| My lists, Discover, More drawer | Not started; the phone tab bar shows Home, Libraries, Search and Settings. |
| Akaru Link | Not started. |
| Picture in Picture | Not possible with MPVKit's Metal rendering path, which has no `AVSampleBufferDisplayLayer` output. The app of part 8 uses another build of mpv that has one (`edde746/mpv-build`) and shows films in Apple's small window ([8.5](8-phones-and-tablets.md)). |
| Storyboard scrub thumbnails | The FFI exposes no seek previews, so the scrubber shows no thumbnails. The core already loads them for the desktop player (`akaru-app` playback, `akaru-plex` previews); milestone 2 should expose them through a view. |
| Plex server choice after sign-in | Implemented (`select_plex_server`) but unverified without a Plex account. |
| Title page | No source picker, version or track choice, cast, related titles or list editor yet. |
| Settings | Only the profile settings listed in the Settings page; no server-specific, download, tracker or extension settings. |
| Card hover popups | Out of scope on touch (6.3.2, 6.3.3). |

## Review checks on macOS

The Swift player tests, FFI tests, generated token check and both iOS Clippy targets passed.
Workspace Clippy reported two existing Slint warnings. The full workspace test run on this Mac
also exercised unrelated targets. AniList and tracker loopback tests timed out, the library
fixture could not create a non-UTF-8 filename, and three Slint read-aloud and spoiler assertions
failed. Running with a canonical temporary directory resolved the extension test’s path mismatch.
The tracker suite passed separately. AniList failures also occurred in isolation.
