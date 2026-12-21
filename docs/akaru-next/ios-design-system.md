# iOS & iPadOS Design System (`AkaruUI`)

`apple/Packages/AkaruUI` translates the Slint desktop design system (`crates/akaru-slint/ui/` and `crates/akaru-theme/`) into SwiftUI for iOS 18, macOS 15, and tvOS 18. All views are `@MainActor` and consume plain `Sendable` value models defined inside `AkaruUI` (`Models.swift`), keeping the package decoupled from UniFFI / `akaru-app` core records.

## Slint to Swift Mapping

| Slint source | Swift file | Primary Swift types |
|---|---|---|
| `crates/akaru-theme/src/tokens.rs`, `ui/generated/tokens.slint` | `Sources/AkaruUI/Tokens.swift` | `AkaruTokens`, `AkaruDefaultTheme` |
| `ui/components/page-layout.slint`, `poster.slint` (`PosterMetrics`), `episode.slint` (`EpisodeMetrics`), `grid.slint` (`GridMetrics`) | `Sources/AkaruUI/LayoutMetrics.swift` | `AkaruLayoutMetrics` |
| `crates/akaru-theme/src/presets.rs`, `theme.rs`, `ui/generated/theme.slint`, `tokens.slint` (`Hues`, `Overlay`) | `Sources/AkaruUI/Colors.swift` | `Hues`, `OverlayColors`, `ThemeScheme`, `Theme` |
| `ui/generated/tokens.slint`, `ui/title.slint` (`TitleMetrics`), `ui/components/hero.slint`, `ui/settings.slint` | `Sources/AkaruUI/Typography.swift` | `AkaruTypography` |
| `ui/generated/tokens.slint`, `ui/components/rail.slint`, `carousel.slint`, `buttons.slint` | `Sources/AkaruUI/Motion.swift` | `AkaruMotion` |
| `ui/assets/icons/*.svg`, `ui/components/basics.slint` (`Icon`) | `Sources/AkaruUI/Icons.swift` | `AkaruIconSourceFamily`, `AkaruIcon`, `AkaruIconView` |
| `ui/data.slint`, `ui/components/notifications.slint`, `ui/settings-data.slint` | `Sources/AkaruUI/Models.swift` | `PosterItem`, `HeroSlide`, `EpisodeItem`, `EpisodeRowItem`, `NavItem`, `TopMenuOption`, `NoticeItem`, `SettingRowItem`, `DownloadStatus` |
| `ui/components/basics.slint` (`FocusRing`), `ui/components/buttons.slint` (`ButtonRing`) | `Sources/AkaruUI/FocusRing.swift` | `FocusRing`, `ButtonRing`, `View.akaruHover(_:)` |
| `ui/components/buttons.slint` (`SoftBadge`, `ScoreBadge`), `basics.slint` (`AudienceScore`), `poster.slint` (`StatusPill`, `AiringBadge`) | `Sources/AkaruUI/Badges.swift` | `SoftBadge`, `ScoreBadge`, `AudienceScore`, `StatusPill`, `AiringBadge`, `BadgeTone`, `BadgeSize` |
| `ui/components/buttons.slint`, `basics.slint` (`PillButton`), `download-button.slint` | `Sources/AkaruUI/Buttons.swift` | `AkaruButton`, `AkaruIconButton`, `PillButton`, `ToggleSwitch`, `CapsuleToolbar`, `DownloadButton`, `ButtonIntent`, `AkaruButtonSize` |
| `ui/components/basics.slint` (`SectionHeader`) | `Sources/AkaruUI/SectionHeader.swift` | `SectionHeader` |
| `ui/components/poster.slint` (`PosterCard`, `ConcealedCard`) | `Sources/AkaruUI/PosterCard.swift` | `PosterCard`, `ConcealedCard` |
| `ui/components/episode.slint` (`EpisodeCard`, `WatchedEpisodeTreatment`, `WatchedLabel`) | `Sources/AkaruUI/EpisodeCard.swift` | `EpisodeCard`, `WatchedEpisodeTreatment`, `WatchedLabel` |
| `ui/title.slint` (`EpisodeItem`) | `Sources/AkaruUI/EpisodeRow.swift` | `EpisodeRow` |
| `ui/components/poster.slint` (`PosterRail`, `Dots`), `episode.slint` (`EpisodeRail`) | `Sources/AkaruUI/Rail.swift` | `RailDots`, `RailSection`, `PosterRail`, `EpisodeRail` |
| `ui/components/hero.slint` (`BackdropSpotlight`), `banner.slint` (`MediaBackdrop`) | `Sources/AkaruUI/HeroBanner.swift` | `HeroBanner` |
| `ui/components/tabs.slint` (`GenreChips`, `Chip`) | `Sources/AkaruUI/GenreChips.swift` | `GenreChips` |
| `ui/components/tabs.slint` (`Segmented`) | `Sources/AkaruUI/SegmentedControl.swift` | `SegmentedControl` |
| `ui/settings.slint` (`PreferenceRow`, `AppearanceSection`, `SettingsSidebar`) | `Sources/AkaruUI/SettingsRow.swift` | `SettingsRow`, `SettingsSectionCard`, `SettingsSidebarTab` |
| `ui/components/notifications.slint` (`NoticeCard`, `NotificationStack`) | `Sources/AkaruUI/Toast.swift` | `ToastCard`, `ToastStack` |
| `ui/downloads.slint` (`EmptyCard`) | `Sources/AkaruUI/EmptyStateView.swift` | `EmptyStateView` |
| `ui/components/basics.slint` (`Waiting`), `ui/app.slint` (`route-loading`) | `Sources/AkaruUI/LoadingStateView.swift` | `WaitingIndicator`, `RouteLoadingBadge`, `SkeletonBlock`, `LoadingStateView` |
| `ui/playback-failure.slint` (`PlaybackFailureSheet`), `docs/akaru-next/6-interface-and-experience.md` (6.5.14) | `Sources/AkaruUI/ErrorStateView.swift` | `ErrorStateView` |
| `ui/components/rail.slint` (`Rail`, `RailItem`, `RailAvatar`), `logo.slint` (`AkaruLogo`) | `Sources/AkaruUI/IconRail.swift` | `IconRail`, `AkaruLogoMark`, `NavigationEdge`, `NavigationLook` |
| `ui/components/top-bar.slint` (`TopBar`, `MenuItem`) | `Sources/AkaruUI/TopMenu.swift` | `TopMenu` |

## Icon Families in the Slint App

The Slint UI uses 69 SVG assets under `crates/akaru-slint/ui/assets/icons/` drawn from the families recorded in `assets/licenses/`:

- **Lucide** (ISC, primary family, used for all Akaru-specific slots such as `libraries`, `live-tv`, `music`, `novels`, `downloads`, plus player/media/UI controls)
- **BoxIcons** (MIT: `chevron-left`, `chevron-right`, `extensions`, `heart`, `star`, `star-solid`)
- **RemixIcon** (Apache-2.0: `book-open`, `lists`, `signal-tower`)
- **Ionicons** (MIT: `home`)
- **Material Design Icons** (Apache-2.0: `back`)
- **Feather** (MIT)
- **Custom / Brand** (`anilist`, `flag-us`)

All 69 names are mapped to SF Symbols in `Icons.swift` (`AkaruIcon`).

## Deviations from Slint and Reasons

1. **Icons mapped to SF Symbols (`Icons.swift`)**: `AkaruUI` does not bundle the 69 Slint SVGs into an Xcode asset catalog yet, so `AkaruIcon` maps each Slint asset name to a standard SF Symbol available across iOS 18, macOS 15, and tvOS 18. Brand/flag assets without SF Symbol equivalents (`anilist`, `flag-us`) map to `a.square.fill` and `flag`.
2. **Akaru mark vector (`AkaruLogoMark` in `IconRail.swift`)**: Rather than bundling `crates/akaru-slint/ui/assets/logo/mark.svg` as a separate asset, `AkaruLogoMark` draws the exact `mark.svg` geometry (circle `r = 52`, `stroke-width = 26` and rounded stem `x = 167, y = 70, 26×110, rx = 13` in a `256×256` coordinate space) via SwiftUI `Canvas`, preserving the `40×40` frame, `size * 58 / 256` continuous corner radius, `#000000` fill, and `white.opacity(0.16)` border.
3. **Button naming (`AkaruButton`, `AkaruIconButton`)**: Slint names its components `Button` and `IconButton`. SwiftUI reserves `Button` in its core namespace, so `AkaruButton` and `AkaruIconButton` avoid shadowing `SwiftUI.Button`.
4. **Native SwiftUI springs (`Motion.swift`)**: Slint lacks spring easing and fits `spring-pill`, `spring-page`, and `spring-hero` to `cubic-bezier` curves (`crates/akaru-theme/src/tokens.rs`). `AkaruMotion` uses the exact `(mass, stiffness, damping)` tuples directly via SwiftUI `.interpolatingSpring(mass:stiffness:damping:)`.
5. **System blur materials (`Buttons.swift`, `SegmentedControl.swift`, `IconRail.swift`)**: Slint applies a raw `backdrop-blur` radius (`24px` for glass buttons/segments, `14px` for translucent navigation) with a tinted fill. `AkaruUI` layers `.ultraThinMaterial` beneath `Theme.background.opacity(...)` so Apple's Reduce Transparency and platform backdrop compositing work automatically.
6. **tvOS 18 platform guards (`FocusRing.swift`, `SettingsRow.swift`)**: Because `Package.swift` targets tvOS 18 alongside iOS 18 and macOS 15, `View.onHover` and `SwiftUI.Slider` are unavailable on tvOS. `akaruHover` compiles to a pass-through on tvOS, and `.slider` settings rows render `-` / `+` `AkaruIconButton` steppers on tvOS.
7. **Horizontal rail scrolling (`Rail.swift`)**: Slint implements custom pixel-based pointer dragging and wheel coasting in `carousel.slint` (`RailViewport`). `AkaruUI` uses native `ScrollView(.horizontal)` with `LazyHStack` and `ScrollViewReader` so touch momentum, trackpad inertia, and tvOS focus scrolling remain native while keeping `RailDots` (`<= 30` positions) and chevron paging controls (`> 30`).
8. **Touch-first omission of pointer hover popups and inline trailers (`PosterCard.swift`, `HeroBanner.swift`)**: Per section 6.3.2 and 6.3.3, touch shells (iPadOS / iOS) do not show `HoverPopup` card overlays or autoplay muted mpv trailers inside `HeroBanner`. Those desktop/video-layer behaviours live outside `AkaruUI`.
9. **Poster card score badge style (`PosterCard.swift`)**: `poster.slint` places `AudienceScore` at bottom-right whereas section 6.4.3 / 6.5.6 specifies `ScoreBadge` (`56×28`, top-left 8 px rounded corner). `PosterCard` defaults to `.audience` (matching Slint) and exposes `PosterScoreStyle.userCardCorner` and `.userPill` so callers can select either.
10. **Error and empty state illustrations (`EmptyStateView.swift`, `ErrorStateView.swift`, `LoadingStateView.swift`)**: Section 6.5.14 specifies a 128 px custom illustration that is not yet in the repository, and Slint spreads empty/loading/error UI across `EmptyCard`, `Waiting`, `route-loading`, and `PlaybackFailureSheet`. `AkaruUI` provides dedicated SwiftUI views using SF Symbol icons (`40` / `44` pt) until the illustration artwork is added.
11. **Missing scalar metrics added to `crates/akaru-theme/src/tokens.rs`**: Constants defined only inside individual `.slint` files (`rail-dock-gutter`, `rail-dock-cap-padding`, `rail-bar-height`, `navigation-blur-radius`, `top-menu-compact-item-padding`, `top-menu-item-height`, `poster-caption-height`, `episode-caption-height`, `grid-gap`, `glass-blur`, `toast-width`, `toast-padding`, `toast-spacing`, `settings-tab-width`, `settings-tab-row-height`, `settings-section-radius`, `settings-row-min-height`, `text-title-md`, `text-title-lg`, `text-editorial-title`, `text-settings-heading`, `backdrop-focal-y`, `badge-tracking`) were added to `akaru-theme/src/tokens.rs` and regenerated via `AKARU_UPDATE_TOKENS=1 cargo test -p akaru-theme` so `Tokens.swift` and `tokens.slint` stay synchronized.
12. **`Package.swift` tools-version directive**: Line 1 of `apple/Packages/AkaruUI/Package.swift` uses `// swift-tools-version: 6.0`, which Swift Package Manager requires as manifest syntax.
13. **Compact-width `HeroBanner`, `TopMenu` overflow and `ToastStack` max-width (`HeroBanner.swift`, `TopMenu.swift`, `Toast.swift`)**: On desktop/Slint, `BackdropSpotlight` hides below `1024 px` and `NotificationStack` is fixed at `360 px`. Below `AkaruTokens.heroCompactBreakpoint` (`600 pt`) `HeroBanner` stacks a centred `124 pt` cover above the eyebrow, a three-line title, genres, a score and episode row that wraps onto two lines when it does not fit, the synopsis and the button, so a phone never truncates the title or collapses the meta row; it also takes decoded `HeroArtwork` (cover and backdrop) from the host instead of loading URLs. `TopMenu` shows every item at its regular padding, then at compact padding, and when neither fits collapses into a menu labelled with the current item, so items are never clipped. `ToastStack` uses `maxWidth: AkaruTokens.toastWidth` (`360 pt`) so it does not overflow narrower viewports.
14. **Scrollable rail focus ring padding (`Rail.swift`)**: `PosterRail` and `EpisodeRail` add `4 pt` padding around `LazyHStack` inside `ScrollView(.horizontal)` so `FocusRing` (`spread: 3`) is not clipped by the scroll viewport.

## Verification & Slint Alignment Fixes

- **Swift 6 compilation (`Badges.swift`, `SettingsRow.swift`, `IconRail.swift`)**: Replaced invalid mixed `.frame(minWidth:height:)` calls with chained `.frame(minWidth:)` + `.frame(height:)` so `swift build` (macOS 15) and `xcodebuild` (iOS 18 Simulator, tvOS 18 Simulator) build with Swift 6 strict concurrency and zero warnings.
- **Bundled `Inter` font faces (`Package.swift`, `Typography.swift`, `Resources/Fonts/Inter-*.ttf`)**: Copied the five `Inter` static TTF faces (`Regular`, `Medium`, `SemiBold`, `Bold`, `ExtraBold`) from `crates/akaru-slint/ui/assets/fonts/` into `AkaruUI` resources, registered them once via `CTFontManagerRegisterFontsForURL`, and mapped `AkaruTypography.font(size:weight:)` to their exact PostScript face names.
- **Buttons & toggles (`Buttons.swift`)**: Restored `1 px` `grayOutline` border when `glass: true` (matching `buttons.slint`), matched Slint press scales (`0.985` / `0.97`, `1.0` hover), added `isFocused` `theme.ring` border to `ToggleSwitch`, and added `.lineLimit(1)` + `.fixedSize(horizontal: true, vertical: false)` on button labels to prevent wrapping in narrow containers.
- **Badges (`Badges.swift`)**: Set `.md` `SoftBadge` horizontal padding to `10 pt` (`label.preferred-width + 20px` in `buttons.slint`), set `ScoreBadge` text/star tint to `OverlayColors.light` across all tiers for light-theme (`Paper`) contrast and Slint parity, and applied `.lineLimit(1)` + `.fixedSize(horizontal: true, vertical: false)` to badge labels.
- **Cards & rows (`EpisodeCard.swift`, `EpisodeRow.swift`)**: Pinned `EpisodeCard`'s `episode.left` label independently `12 pt` from the bottom edge (matching `episode.slint`), and switched film-mode `Info` / `PlayFrom` buttons in `EpisodeRow` to `.graySubtle` (matching `title.slint`).
- **Chips & segmented controls (`GenreChips.swift`, `SegmentedControl.swift`)**: Fixed pressed-state alpha stacking by rendering pressed/hover/focus fills inside `ButtonStyle`, animated hover/focus/pressed transitions, centered `GenreChips` inside `GeometryReader` when narrower than the viewport, and set `SegmentedControl` segment height to `chipHeight - 2` (`38 pt`) inside the `42 pt` container (`2 pt` inset around the pill, matching `tabs.slint`).
- **Settings rows (`SettingsRow.swift`)**: Fixed rest background alpha from `theme.subtle.opacity(0.025)` (`0.0015`) to `theme.ink.opacity(0.025)` (`Theme.subtle.with-alpha(0.025)` in `settings.slint`), set `.textField` width to `114 pt`, and added `@FocusState` focus fill/border styling matching `field.slint`.
- **Notifications (`Toast.swift`)**: Matched non-floating active background (`accentColor.opacity(0.08)`) and `"Cooldown ended"` muted status tint from `notifications.slint`.
- **Navigation (`IconRail.swift`, `HeroBanner.swift`)**: Fixed floating horizontal dock height (`50 pt` capsule + `5 pt` vertical padding = `60 pt` total `railBarHeight`), gated `.ultraThinMaterial` on `blurEnabled && blending > 0`, added floating opaque vertical rail drop shadow (`0.19` opacity, `6 pt` radius, `y: 3`), aligned expanded item spacing/weight (`48 pt` icon box, `weightRegular`) and avatar gradient (`brand400 -> brand700`, `theme.ink`) to `rail.slint` / `profiles.slint`, collapsed empty `HeroBanner` height to `0`, added `18 pt` hit height and hover tint on hero dashes, and matched `22 pt` editorial bottom padding when `dashCount <= 1`.

## Gallery App & Screenshots

- **`apple/Gallery/`**: XcodeGen-based iOS 18 SwiftUI gallery app (`apple/Gallery/project.yml`; generated `.xcodeproj` is gitignored) showcasing all `AkaruUI` components and states with bundled local sample artwork (`Resources/Artwork/*.png`), a live switcher for all 15 `Theme.all` presets (defaulting to `.default`), and `--page` / `--theme` launch arguments plus `akarugallery://page/<slug>?theme=<id>` deep links.
- **`scripts/apple/gallery-shots.sh` & `docs/akaru-next/ios-shots/gallery/*.png`**: Captures pages `01-tokens` through `08-themes` (`01-tokens.png`..`08-themes.png` for iPhone; `-ipad.png` for iPad when run directly).
