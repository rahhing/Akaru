# Part 6: Interface and experience

[Back to the blueprint index](README.md)

- [6.1 Direction](#61-direction)
- [6.2 Information architecture](#62-information-architecture)
- [6.3 Shell per form factor](#63-shell-per-form-factor)
- [6.4 Visual language](#64-visual-language)
- [6.5 Components](#65-components)
- [6.6 Pages](#66-pages)
- [6.7 Player chrome](#67-player-chrome)
- [6.8 Interaction](#68-interaction)
- [6.9 Akaru's own concepts inside the Seanime frame](#69-akarus-own-concepts-inside-the-seanime-frame)
- [6.10 Fidelity and verification](#610-fidelity-and-verification)
- [6.11 Interface settings](#611-interface-settings)
- [6.12 Decisions](#612-decisions)
- [6.13 The Slint frontend as built](#613-the-slint-frontend-as-built)

## 6.1 Direction

Akaru's interface is based on Seanime's web interface (version 3.10.5, `seanime-web` at
`d4d58b22`). The information architecture, shell layout, visual language, component vocabulary,
motion and interaction model follow Seanime. Someone who knows Seanime should find every page
where they expect it and recognize how it looks and behaves.

What "based on" means in practice:

- **Redrawn natively.** Principle 1 still holds: no web view anywhere. Slint and SwiftUI draw
  Seanime's design; nothing of Seanime's React code ships. Numbers in this part (sizes, colours,
  timings) come from Seanime's source so the native versions can match them.
- **Akaru's identity stays.** The Akaru name and mark replace Seanime's in the rail and on every
  surface. Seanime's name, logo and artwork are never shown as Akaru's.
- **Licensing.** Seanime and Akaru are both GPL-3.0, so reusing Seanime's design and, where
  useful, its assets is compatible. Each reused asset is listed in `assets/licenses` with its
  origin.
- **One design across form factors.** Seanime is a desktop-first web app with a responsive
  mobile layout. Akaru extends the same design to phones, tablets and TVs with the adaptations in
  [6.3](#63-shell-per-form-factor), rather than inventing a different app per platform.
- **Akaru's extra domains fit Seanime's patterns.** Media servers, live TV, music and downloads
  have no counterpart in Seanime. They get pages built from Seanime's components and slots in its
  navigation, never a second navigation system ([6.2](#62-information-architecture)).

Where Akaru deliberately departs from Seanime, the reason is one of these: accessibility (focus
rings, contrast, reduced motion, screen readers), TV and remote input, native text input and menus
on Apple platforms, and the performance budgets in [part 1, section 1.10](1-architecture-and-ffi.md#110-performance-budgets).
Each departure is listed where it occurs.

Conventions for the rest of this part:

- **Seanime source paths** are relative to `seanime-web/src`; `features/` stands for
  `app/(main)/_features/`.
- **Units.** Sizes are logical pixels in Slint and points on Apple platforms, and 1 rem is 16 px.
- **Breakpoints.** "From 1024 px" means a content window at least that wide. Seanime's
  breakpoints are 640, 768, 1024, 1280 and 1536 px, plus 1600, 1800, 2000, 2200 and 2400 px for
  wide screens.
- **Seanime Denshi** is Seanime's Electron desktop build. It is cited where it solves a
  native-app problem that the web build leaves to the browser.

## 6.2 Information architecture

Akaru keeps Seanime's destinations, their order and their grouping. Akaru's own destinations take
slots in the same structure. Each one appears only when the user has something behind it, the
way Seanime shows Manga only when manga is enabled.

Every destination is a `Route` variant ([part 1, section 1.4](1-architecture-and-ffi.md#14-state-commands-and-views)).
Detail pages take parameters instead of nesting, as Seanime's routes do.

### 6.2.1 Navigation bar

The links, tools, counts and menus are one model that every way of drawing the navigation shares.
"Match the style" is the default: the chosen style brings its own look, and the Floating style uses
the bar described here. Choosing top, left, right or bottom shows this bar in that place with any
style. Every position uses the same links, the same material and the same selection.

| Place | Items, in order |
|---|---|
| Bar | Akaru mark, Home, Libraries, Discover, Schedule, Manga, Novels, Music, My lists, More |
| Tools | Search, Downloads, Notifications, Settings, profile picture |
| More | Stats, Live TV when it is on, Extensions, Match inbox, Auto downloader when it is available, Akaru Link when it is on, Refresh this page |

A side bar with at least 824 px of height lists the items of More directly and has no More button.
Shorter side bars keep it, so every link stays at least 36 px high.

**Badges**

| Item | Counts | Colour |
|---|---|---|
| Extensions | updates | red |
| Auto downloader | items waiting | red |
| More | the two above; connected Link devices when both are zero | red, grey for Link |
| Downloads | queued and running downloads of the active profile | grey |
| Notifications | unread notices | grey |
| Akaru Link | connected devices | grey |

A count above 99 reads "99+".

**Notifications.** The panel opens under the top bar, or beside a bar in another position. Notices also arrive as:

- toasts;
- system notifications ([part 1, section 1.9.1](1-architecture-and-ffi.md#191-apple-swiftui-with-appkit-and-uikit));
- badges on the bar.

**Profile menu.** Seanime's avatar menu signs in to or out of AniList. Akaru's menu:

- lists the profiles to switch to (a protected profile asks for its PIN);
- lists the linked accounts;
- ends with "Sign out".

### 6.2.2 Page changes

A page leaves in 90 ms and the next one fades in and rises 10 px over 220 ms, so the change is over
within 350 ms. Rows that appear with the page keep to the same time. The old page stays
drawn until it has left, so no empty page appears between them. Opening another title, library,
album, manga or novel from a page of the same kind swaps the content at once and plays only the
entrance. There is no transition to or from the player, between settings panels, or with reduced
motion. Loading and navigation never wait for it.

The artwork behind the old page stays lit beneath the change and gives way to the artwork of the new
page, so the window never goes black between two pages with artwork. A page whose own artwork has not
arrived starts with the previous artwork and cross-fades to its own. When none has arrived after
520 ms, the previous artwork fades out.

### 6.2.3 Inside pages

Sub-navigation uses Seanime's in-page tabs and overlays, never extra rail items.

**In-page tabs**

| Page | Tabs |
|---|---|
| Discover | Anime, Manga; plus Movies & TV when the profile has a Seerr account |
| Title page | Library, Torrent streaming, Debrid streaming, Online streaming, plugin tabs; a season row when the title has server seasons |
| Novels | Light novels, Web novels |
| My lists | Anime, Manga, Stats; plus Movies & TV when Trakt or Simkl is linked |
| A server library | Library, Collections, Playlists, Folders |
| Live TV | Guide, Channels, Recordings, Rules |
| Downloads | Queue, Saved, Rules |
| Match inbox | To review, Scans, Ignored, Hidden |
| Extensions | Installed, Browse |
| Auto downloader | Rules, Scoring, Queue, Settings |
| Settings | a left-hand tab list ([6.6.15](#6615-settings)) |

**Overlays, not routes**, as in Seanime:

- the player and its mini-player;
- the manga and book readers;
- torrent search (a bottom sheet);
- the title preview (a modal);
- Library Explorer (a bottom sheet);
- the "Play from" source drawer;
- Spotlight;
- Akaru Link (a modal);
- music's Now Playing (a sheet).

### 6.2.4 Routes

| `Route` | Seanime path | Page |
|---|---|---|
| `Home` | `/` | Home |
| `Libraries` | — | Libraries |
| `Library { server, library, tab }` | — | One server library |
| `LiveTv { tab }` | — | Live TV |
| `Album { .. }`, `Artist { .. }` | — | Music |
| `Schedule` | `/schedule` | Schedule |
| `Manga` | `/manga` | Manga home |
| `Novels` | — | Novels home |
| `MyLists { tab }` | `/lists` | My lists |
| `Discover { tab }` | `/discover?type=` | Discover |
| `Search { filters }` | `/search?…` | Advanced search |
| `Title { key, tab }` | `/entry?id=&tab=` | Title page (anime, show or movie) |
| `MangaTitle { id }` | `/manga/entry?id=` | Manga title |
| `Person { key }` | — | Person |
| `Torrents` | `/torrent-list`, `/torrent-client` | Torrent list |
| `Debrid` | `/debrid` | Debrid |
| `MatchInbox { tab }` | `/scan-summaries` | Match inbox |
| `AutoDownloader { tab }` | `/auto-downloader` | Auto downloader |
| `Downloads { tab }` | `/sync` | Downloads |
| `Extensions { tab }` | `/extensions?tab=` | Extensions |
| `PluginPage { plugin, page }` | `/webview?id=` | A plugin page, drawn natively |
| `Settings { tab }` | `/settings?tab=` | Settings |

How routes are reached:

- **Plugins.** The Seanime path column is how plugin `navigateTo` calls resolve
  ([part 3, section 3.4](3-extensions-and-marketplace.md#34-host-api-and-the-seanime-compatibility-layer)).
- **Deep links.** `akaru://play` and `akaru://live` keep their grammar and open the player over
  the current page. The facade represents these intents as `Route::Play` and `Route::Tune`,
  with typed targets and the optional legacy profile reference. Open and external player
  callbacks also have dedicated variants.
- **Satra 2 tabs** map to Akaru like this:

  | Satra 2 tab | Akaru destination |
  |---|---|
  | Discover | Home |
  | Explore | Discover |
  | Libraries | Libraries |
  | Live TV | Live TV |
  | Downloads | Downloads, in the bottom group |
  | Settings | Settings, in the bottom group |

## 6.3 Shell per form factor

Seanime has one responsive web layout: the rail and top menu from 1024 px, and a hamburger menu
with a drawer below that. Akaru uses that layout wherever a pointer is the main input, and adapts
it for touch phones and TVs.

| Form factor | Slint | Apple | Shell |
|---|---|---|---|
| Desktop | Linux, Windows | macOS | [6.3.1](#631-desktop) |
| Tablet | Android tablets | iPadOS | [6.3.2](#632-tablet) |
| Phone | Android phones | iPhone | [6.3.3](#633-phone) |
| TV | Android TV | tvOS | [6.3.4](#634-tv) |

Seanime's layout is used on every form factor except phones (decision D14). The device class
decides the shell, not the window: iPhone on Apple; on Android, a device whose smallest screen
width is under 600 dp. Window width only changes the layout inside a shell.

### 6.3.1 Desktop

**Navigation bar**
- **Material:** `paper` with a 28 px blur behind it. Transparency starts at 40 %; at 0 % the bar is
  solid and has no blur.
- **Top and bottom:** a 50 px capsule, centred, moved aside when it would meet the window buttons on
  either side. Links are 38 px high.
- **Left and right:** full height, 72 px wide, or 212 px with names.
- **Names** are one choice:

  | Choice | Top and bottom | Left and right |
  |---|---|---|
  | Icons only | icons with tooltips | icons with tooltips |
  | On hover | names when there is room | names while the pointer is over the bar |
  | Always | names when there is room | names always, and the page starts beside them |

  As a window narrows, the top and bottom bars first tighten the space around the names and then
  show icons.
- **Page space:** `ShellLayout.page-top` is the space a page keeps free at its top: 84 px under the
  top bar, 48 px when only window buttons are there, nothing when the system draws the frame.
  Pages scroll behind a bottom bar and keep its height free after their last row; other pages end
  above it.

**Scrolling.** Each page has one vertical scroll, in the content column. Banners sit behind it,
fixed, and read its offset for the dimming in [6.5.4](#654-banners).

**Window frame**
- **macOS:**
  - A transparent title bar with full-size content.
  - The top bar starts after the traffic lights. A left bar starts below them.
- **Windows and Linux:**
  - There is no system frame. The bar and a strip along the top edge are the drag area.
  - Window buttons sit at the strip's trailing end:
    - 38 px slots with 32 px hit boxes, rounded 8 px;
    - close turns red-500 on hover;
    - with the bar at the top they sit on its middle line, 43 px below the window edge;
    - with the bar at a side or the bottom they share one capsule of the bar's material, so pages
      can scroll behind them;
    - with the bar at the right they take the place of its logo, unless the bar always shows its
      names and is wide enough for both.
  - On Windows, the maximize button reports itself to the system so that Snap Layouts work.
  - On Linux, the buttons follow the desktop's button layout when the settings portal provides
    it.

**Back and forward**
- A round button in the rail; Forward appears beside it on hover (Seanime Denshi).
- Mouse buttons 4 and 5.
- The keys in [6.8.1](#681-keyboard).

**Player.** The bar hides during full-window and full-screen playback.

### 6.3.2 Tablet

Tablets use the desktop shell at every width, with the touch rules of [6.8.2](#682-pointer-and-touch):
- no hover popups;
- a long press opens the context menu;
- hover effects return when a trackpad or mouse is attached.

Narrow windows depart from Seanime's below-1024 px behaviour:
- **640–1023 px** (a portrait tablet, or half of a split screen): the rail stays and only the top
  menu hides. Seanime would hide the rail too, leaving a portrait tablet with nothing but a menu
  button.
- **Below 640 px** (a narrow split-screen or Slide Over window): Seanime's menu button and
  drawer.

### 6.3.3 Phone

Seanime has no phone shell: below 1024 px it shows the top bar with a hamburger and the left
drawer. Akaru keeps the rest of that layout, but uses a bottom bar for the main destinations. A
top-left hamburger is out of thumb reach and hides where you are (decision D15).

**Bottom bar**

| Platform | Drawn by | Look |
|---|---|---|
| Android | Slint | 64 px tall plus the gesture inset, on `paper`, with a `border` line on top. Icons are 24 px in `muted`; the current one is white on a 56 × 32 px `subtle` pill. Labels are 12 px. |
| iPhone | the native tab bar (D15) | the same icons, as template images |

- **Slots:** Home, Libraries (Schedule when no server is connected), My lists, Discover, More.
- **More** opens the drawer, which lists every other rail item in rail order, then the bottom
  group.

**Top bar**
- Transparent over the banner: 56 px tall plus the status bar inset.
- The Akaru mark at the left; Spotlight and the profile avatar at the right.
- This replaces Seanime's 80 px bar with its hamburger.

**Pages** follow Seanime's layout below 1024 px:
- poster grids have two columns;
- below 768 px, rails show one episode card at a time and have no dots;
- there are no hover popups;
- the Discover hero is hidden, and Home's Continue watching hero becomes the plain Continue
  Watching rail;
- the title page banner is 320 px tall under a 70 % dim, with a centred 150 px cover and a
  centred title;
- the list editor is a sheet instead of a popover.

**Touch**
- Tap opens an item.
- A long press opens the context menu; on iOS this is the native preview menu.
- Rails scroll with momentum.

### 6.3.4 TV

TV keeps the desktop layout and adapts it for viewing distance and the D-pad.

**Canvas**
- Pages are laid out on a 1280 × 720 canvas and scaled to the screen: 1.5× at 1080p, 3× at 2160p.
- That canvas is at Seanime's 1280 px breakpoint, so TV gets the desktop layout at desktop
  proportions.
- Content stays inside a 5 % safe area (64 × 36 px); banners run to the screen edges.

**Navigation.** Android TV and tvOS both use the Seanime rail (decision D14):
- Moving focus into the rail expands it to 260 px with labels (Seanime's expanded panel: opaque
  `background`, rounded trailing corners, 300 ms).
- Moving focus out collapses it.
- There is no top bar: a second row of destinations would cost a
  focus stop on every page.
- On tvOS the rail is a focus section (`.focusSection()`) of the system focus engine, so the
  remote's swipes and clicks move through it like any tvOS list.

**Focus replaces hover**
- A focused card scales to 1.08, with a 3 px white ring that follows the card's corner radius.
  Seanime has no TV focus style, so this is a departure.
- Card hover popups are off. Instead:
  - after Seanime's 600 ms banner delay, the focused card's artwork becomes the page banner;
  - a hero block at the top left describes the focused title, using the Discover hero's
    metadata: title, genres, scores, the episode line and a two-line synopsis.

**Rails** have no dots or arrows. Focus moves item by item, and each row remembers its focused
item (`akaru-focus`, [part 1, section 1.9.2](1-architecture-and-ffi.md#192-slint-linux-windows-android-android-tv)).

**Back**, step by step:
1. closes the player overlay;
2. moves focus from the content to the rail;
3. goes to Home;
4. asks before exiting.

**Trailers** in the banner start only after focus has rested on one card for 3 s, and only when
trailers are enabled.

## 6.4 Visual language

All values come from Seanime's `app/globals.css`, `tailwind.config.ts` and `lib/theme/`. The
token source file ([6.10](#610-fidelity-and-verification)) holds them. The core derives a theme
from a background and an accent ([6.4.2](#642-themes)), and the frontends bind to the result, so
a theme change needs no rebuild.

### 6.4.1 Colour tokens

Default theme:

| Token | Value | Use |
|---|---|---|
| `background` | `#070707` | Window and page background |
| `foreground` | `rgb(209 209 209)` (gray-200) | Body text |
| `paper` | `rgb(11 11 11)` | Cards, modals, popovers, drawers |
| `paper-lighter` | `rgb(13 13 13)` | Dropdown and context menus |
| `popup` | `rgb(11 11 11)` (gray-950) | Card hover popup |
| `ink` | `#ffffff` in the dark scheme | Emphasised and current text; the colour the tiers below are made from |
| `border` | `ink` at 10 % (8 % in a custom theme) | Every border |
| `muted` / `muted-highlight` | `ink` at 40 % / 60 % | Secondary text, inactive icons |
| `subtle` / `subtle-highlight` | `ink` at 6 % / 8 % | Hover and current-item fills |
| `brand` | brand-300 `#c7c2ff` | Brand-coloured text |
| `ring` | brand-200 | Focus ring on brand controls |
| `media-accent` | `#ffffff` | Player seek line and thumb |
| `red`, `orange`, `green`, `blue`, … | the hue's 300 shade | Status text |

Hierarchy comes from white at 6, 10 and 40 % over near-black, not from grey surfaces. The accent
is the only colour that is neither status nor artwork.

In this part, "white" on page surfaces means `ink`. Over video and over artwork scrims, white
stays literal white, because those backgrounds are dark in every scheme.

**Gray scale**, as one value per RGB channel:

| 50 | 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 950 |
|---|---|---|---|---|---|---|---|---|---|---|
| 230 | 225 | 209 | 202 | 143 | 90 | 72 | 40 | 20 | 16 | 11 |

**Brand scale**, for the default accent `#6152df` (500):

| 50 | 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 950 |
|---|---|---|---|---|---|---|---|---|---|---|
| 242 240 255 | 238 235 255 | 212 208 255 | 199 194 255 | 159 146 255 | 97 82 223 | 82 67 203 | 63 46 178 | 49 40 135 | 35 28 107 | 26 20 79 |

**Status hues.** Seanime replaces several Tailwind hues with desaturated scales:

| Hue | 300 | 400 | 500 | 600 | 800 |
|---|---|---|---|---|---|
| red | `#e48181` | `#d14747` | `#8a2e2e` | `#672222` | `#2e0f0f` |
| orange | `#e4ad81` | `#d18547` | `#8a572e` | — | `#2e1d0f` |
| green | `#8adab0` | `#53c688` | `#2e8a59` | `#226743` | `#0f2e1e` |
| blue | `#8aacda` | `#5382c6` | `#2e548a` | — | `#0f1c2e` |
| purple | `#c08ada` | `#9f53c6` | `#6b2e8a` | — | — |
| yellow | `#dacd8a` | — | `#8a7a2e` | — | — |
| lime | `#b5da8a` | — | `#5f8a2e` | — | — |
| emerald | `#8adace` | — | `#2e8a7d` | — | — |

Indigo, amber, pink, zinc and rose keep Tailwind's default values.

### 6.4.2 Themes

A theme is a scheme, a background colour and an accent colour. Everything else is derived from
them. The dark scheme uses the formula Seanime applies when a theme is saved
(`components/shared/custom-theme-provider.tsx`):

| Derived token | How it is derived |
|---|---|
| `paper`, `popup`, `paper-lighter` | The background mixed 3, 4 and 5 % toward a light tint. |
| Grays 950 → 50 | The background mixed 2, 5, 10, 18, 32, 48, 64, 78, 88, 94 and 98 % toward `#f8fafc`, which is itself tinted 15 % toward the background. |
| Brand 50–400 | The accent mixed 90, 75, 55, 35 and 15 % with white. |
| Brand 600–950 | The accent mixed with black, from 15 % (600) to 75 % (950). |
| `brand` | The accent mixed 35 % with white. |

Seanime's live preview uses a different formula (lighten and darken), so its preview does not
match the saved theme. Akaru uses the one formula for both.

The presets are listed in [6.11](#611-interface-settings).

**Schemes.** Akaru ships a dark and a light scheme (decision D16):
- The scheme is a field of the theme, and the derivation takes it as an input. The dark scheme's
  constants are the ones above: `ink` is white, and grays and `paper` mix toward light tints. The
  light scheme (Paper) inverts them.
- Components use semantic tokens only (`ink`, `muted`, `paper`, …), never literal white or black
  on page surfaces. The token lint of [part 1, section 1.9.3](1-architecture-and-ffi.md#193-shared-design-language)
  enforces this.
- The `Theme` global is set at run time from the resolved palette (`appearance::apply_palette`), so
  a theme change restyles the window immediately, without a restart.
- Profiles store the scheme with the theme, so a choice survives updates
  ([6.11.4](#6114-presets)).

### 6.4.3 Scores

**User score badge** (`lib/helpers/score.ts`):

| Score | Fill | Text |
|---|---|---|
| below 40 | red-600 at 90 % | inherited |
| 40–59 | amber-800 at 90 % | inherited |
| 60–69 | lime-600 at 90 % | inherited |
| 70–81 | green-600 at 90 % (`#226743`) | white |
| 82 and up | indigo-600 at 80 % | white |

- **On a card:** 56 × 28 px, bold, with only the top-left corner rounded (8 px).
- **Elsewhere:** a full pill with a border.
- **Icon:** a filled star from 90, an outline star below.
- **Text:** the score out of 10, such as "8.5".

**Audience score**: a heart icon on a large badge filled black at 20 %, with the text coloured by
score:

| Score | Text colour |
|---|---|
| below 40 | `#b45d5d` |
| 40–59 | `#9d8741` |
| 60–69 | `#a0b974` |
| 70–81 | `#57a181` |
| 82 and up | indigo-300 |

- This is the green "7.9" on the Discover hero in the reference screenshot.
- "Hide audience score" puts it behind a reveal toggle.
- Titles scored by TMDB or a server use the same badges, with the score scaled to 100.

### 6.4.4 Typography

**Typeface: Inter** (variable, SIL OFL 1.1).
- Embedded in both frontends and used on every Akaru surface, Apple platforms included.
- Native controls keep the system font: text fields, menus and the iPhone tab bar.
- Fallbacks follow the platform's UI font.

| Role | Size and weight | Notes |
|---|---|---|
| h1 | 36 px (48 px from 1024) / 800 | −0.025 em tracking |
| h2 | 30 px / 700 | −0.025 em tracking; every section header |
| h3 | 24 px / 600 | |
| h4 | 20 px / 600 | |
| h5 | 18 px / 600 | |
| h6 | 16 px / 600 | |
| Title page title | 24 px; 32 px from 1024; 41.6 px from 1536 | white at 95 %, shadow `0 1px 10px` black at 20 % |
| Hero title | 30 px, 32 px line height | revealed word by word |
| Top menu | 18.4 px / 600, line height 1 | |
| Card title | 14 px, 16 px from 1024 / 500 | two lines; 18 px / 600 from 2000 |
| Meta text | 14 px | `muted` |
| Field label | 14 px / 600 | |
| Help text | 13.3 px | `muted` |
| Badge | 12 px / 600 | wide tracking |

**Text size** (a departure; Seanime has no setting):
- On phones and TVs, text follows the system text size setting, limited to 0.85–1.5×.
- On desktop, interface zoom does this job ([6.11](#611-interface-settings)).

### 6.4.5 Shape, depth and effects

**Corner radii**

| Radius | Used for |
|---|---|
| 8 px | buttons, poster cards |
| 11.2 px | the card hover popup |
| 12 px | episode cards, popovers, menus, tooltips, toasts, tabs |
| 16 px | rail items, modals, the top corners of bottom sheets |
| full | segmented controls, chips, badges, round buttons |

**Capsule end padding.** Full-pill containers (`border-radius: height / 2`) holding text, icons or
ghost buttons at their ends clear the semicircular caps with horizontal padding of at least
`height / 2` to the endmost glyph (for example, `capsule-toolbar-height` = 56 px with
`capsule-toolbar-padding` = 20 px to 32 px ghost icon buttons in `CapsuleToolbar`, `height / 2` =
20 px on `OfflineSwitch`'s text side, `height / 2` on `ScoreBadge` and `AudienceScore`, and
`max(padding, height / 2)` on rounded `Button` pills).

**Shadows**

| Shadow | Used for |
|---|---|
| small | cards |
| `md`, redefined as `0 1px 3px` black at 10 % plus `0 1px 2px` black at 6 % | covers |
| extra large | modals |
| 2xl | floating pills |

**Gradients**
- Every banner fades into `background` through a stack of gradients ([6.5.4](#654-banners)).
- Posters fade to `#0c0c0c` at 90 % over their bottom half.
- Episode cards fade to `#0c0c0c` at 50 % over their bottom 70 %.

**Halo.** Floating call-to-action pills carry Seanime's multi-colour radial glow (`#fd3a67`,
`#9772fe`, `#fc5ab0`, `#e4c795`, `#8ca8e8`), blurred 100 px at 10 % opacity. Akaru draws it from
a pre-blurred image.

**Blur.** Everything that floats over a film in the player uses one dark translucent fill with a
thin edge: control pills, menus, the seek preview, the episode list, up next and short messages.
Over live video both desktop presenters blur only those shapes, with a quarter-resolution
Gaussian filter that follows each shape and its strength as it moves. Over a still picture or
software video the window blurs them itself. The fill also reads well without any blur. When the
film shrinks beside the episode list, a blurred and darkened copy of it fills the space behind.
While anything lies over the film, the presenters keep mpv's last picture in a texture. A step of
an animation only composes that texture again; mpv draws when the film, the window size or the
colour output changes. The place of the film and its glass shapes reach the video thread when the
window draws, once per picture, so film and controls show the same step.

In the player, never put a changing size on a rounded clip and never fade a piece as large as the
window: both cost a new window-sized layer per picture. Each glass piece fades by itself, and what
only the software path needs is left out when there is no still.

Desktop menus, dropdown lists, sheets, drawers, toasts and tooltips share one surface, `Popout`:
`paper` at 62 % over a 28 px live backdrop blur, a 1 px `ink` border at 12 %, and a soft black
shadow. Menus have a 20 px radius and sheets 24 px. Artwork backdrops use pre-blurred images. On Apple platforms, system materials may stand in where
Seanime blurs, and they follow Reduce Transparency.

**Scrollbars**
- On Windows and Linux: 8 px wide, with a fully rounded thumb in white at 20 % (30 % on hover)
  and no track. The rail has no scrollbar.
- On macOS and touch platforms: the system's overlay scrollbars.

### 6.4.6 Icons

Each slot uses the icon Seanime uses there.
- **Families:** mostly Lucide and BoxIcons, then Material, Feather, Ant Design, Tabler, Remix,
  Font Awesome, Ionicons, Phosphor and Heroicons, with Simple Icons for torrent client logos.
- **Akaru's added slots** use Lucide.
- **Packaging:** the icons actually used are exported once as SVG and compiled into the Slint
  design-system module and the `AkaruUI` asset catalog.
- **Licences:** each family's licence (ISC, MIT, Apache-2.0, CC BY 4.0 or CC0) is recorded in
  `assets/licenses`.

| Where | Size |
|---|---|
| Rail | 20 px |
| Page actions | 24 px |
| Player | 22 px |

### 6.4.7 Motion

| Token | Value | Used for | Source |
|---|---|---|---|
| `spring-pill` | stiffness 500, damping 38, mass 1 (settles in about 300 ms) | the sliding selection of the iOS app; on the desktop a chosen word only glows | `components/ui/tabs/static-tabs.tsx` |
| `spring-page` | stiffness 260, damping 28, mass 0.7 (about 420 ms) | page enter: opacity 0 → 1, y 6 → 0 px | `components/shared/page-transition.ts` |
| `spring-hero` | stiffness 100, damping 20, mass 1 (about 750 ms) | hero metadata sliding in from x −40 px | `app/(main)/discover/_components/discover-page-header.tsx` |
| `press` | 150 ms, `cubic-bezier(0.25, 1, 0.5, 1)` | buttons: hover 1.01 (icon buttons 1.04), press 0.98 (0.96) | `components/ui/button/button.tsx` |
| `fade-fast` | 150 ms ease-in-out | card hover popup | `features/media/_components/media-entry-card-components.tsx` |
| `zoom` | 200 ms ease-out | poster zoom to 1.1 on hover; image load from 0.95 with a fade | same |
| `modal` | 200 ms | modal fade and zoom from 0.95; toasts | `components/ui/modal/modal.tsx` |
| `menu` | 250 ms | popovers, hover cards and menus in and out | `tailwind.config.ts` |
| `tab-panel` | 350 ms | Discover and Lists panels enter with opacity 0 → 1 and y 60 → 0, and leave with opacity 0 and scale 0.99 | `app/(main)/discover/page.tsx` |
| `rail` | 300 ms | rail width; carousel dots | `features/navigation/main-sidebar.tsx` |
| `drawer` | 500 ms | drawers, the reader and the player sliding in | `components/ui/drawer/drawer.tsx` |
| `banner` | 500 ms fade, after a 600 ms wait | home banner image changes | `features/anime-library/_components/library-header.tsx` |
| `hero` | see the breakdown below | Discover hero | `discover-page-header.tsx` |
| `title-reveal` | words fade in with a 200 ms stagger, 2 s each | hero and Continue watching titles | `components/shared/text-generate-effect.tsx` |
| `icon-tilt` | scale 1.05, rotate −2° | rail icons on hover | `components/ui/vertical-menu/vertical-menu.tsx` |

On the desktop, every pop-out except Spotlight follows `Presence`: it fades, rises 10 px and grows from 0.96 over
420 ms, and leaves in 150 ms. It keeps its last content while leaving, ignores clicks, and turns
back from where it is when it opens again. Toasts slide in from the side, and the remaining ones
glide into the free space. Tooltips wait 260 ms. Reduced motion shows and hides all of them at
once. An open sheet keeps keyboard focus inside itself and gives it back to the page on closing.
The page behind an open sheet, menu or drop-down does not follow the wheel.

The `hero` token's parts:
- the container fades in over 1.2 s;
- a slide change takes 900 ms under a 70 % dim;
- the cover goes from scale 0.7 and skew 5° to normal over 500 ms;
- the text slides in from x 10 px over 500 ms, after a 600–700 ms delay.

**Springs per frontend**
- SwiftUI uses the springs as given (`.interpolatingSpring(mass:stiffness:damping:)`).
- Slint has no spring easing. The token generator (`akaru-theme`) fits each spring to a
  `cubic-bezier` and duration at build time. The duration is when the spring stays within 0.5 %
  of its target; the curve stays within 2 % of the simulated spring, which a test checks.

**Reduced motion** (the system setting, or the setting in [6.11](#611-interface-settings)):
- on the desktop every state changes at once, without a fade. Animations take their time from the
  `Motion` global, which hands out 0 ms, and `crates/akaru-ui/tests/reduced_motion.rs` fails when one
  brings its own. `review_shots/still.rs` walks every page, menu and sheet and fails when one is
  drawn more often than a cut needs;
- on iOS springs and slides become 150 ms fades;
- heroes and banners stop rotating and zooming;
- trailers do not autoplay.

**No jumps.** A colour, tint or opacity that follows a state (under the pointer, pressed, chosen,
open) fades over `Motion.quick`, and a part that appears under the pointer fades in instead of being
switched by `visible` or an `if`. `crates/akaru-ui/tests/smooth_changes.rs` reads every `.slint` file
and names the ones that change at once. A part that takes its colour from an animated property of its
parent is listed there as faded elsewhere.

**Scrolling.** `components/scroll.slint` holds the app's own `ScrollView`, `ListView` and
`ScrollBar`: a 3 px line that widens to 7 px under the pointer, in the ink of the page. The widgets
of Slint are not used, because their scroll bar keeps moving with reduced motion.

### 6.4.8 Wording

Every text reads as if one person wrote it.

- Plain everyday words in sentence case, as short as they can be. Labels carry no final stop and
  nothing carries an exclamation mark.
- One name for one thing: movie, show, season, episode, library, server, source, provider, profile
  (a person), scoring (the Auto downloader's points), torrent app, My lists, Match inbox, Akaru Link.
- A button says what it does. An error says what happened and what to do next. Codes and internal
  names go to the log: `text::explain` turns an error into a sentence and logs its technical form.
- Episodes are "S2 E3", or "Episode 3" without a season. Lengths are "24m" and "1h 48m", dates
  "Dec 2, 2026", times "18:00". `text::length`, `text::count` and `text::size` write lengths, counted
  words and sizes; sizes are decimal (KB, MB, GB).
- Parts of a line are separated by " · ", an unfinished action ends in "…", and apostrophes are curly.

## 6.5 Components

Each component lists its Seanime source and the numbers to match. They live in each frontend's
shared component library: the `akaru-slint` design-system module and `AkaruUI`.

### 6.5.1 Navigation bar

**Link**
- **Shape:** a capsule, 38 px high in the top and bottom bars and 36 or 40 px in the side bars; 14 px
  semibold name; 18 to 20 px icon.
- **States:**

  | State | Look |
  |---|---|
  | Rest | 60 % `ink` |
  | Hover | 92 % `ink`, the glow at 42 % |
  | Current | full `ink` with the full glow |
  | Keyboard focus | like hover, with a 1 px `ring` border |

- **Glow:** the letters or the icon give off light themselves; there is no shape behind them. The
  light has the form of the word: three soft layers, tight to wide, drawn once per word by
  `glow.rs` and kept. It is told how wide the word is on the page, so tighter letters, another
  weight and a foreign script all glow where they stand. It rises over 520 ms on the chosen link, over 240 ms under the pointer, and
  dies down over 620 ms. `GlowText` and `GlowIcon` in `components/glow.slint` are the only two parts
  that draw it.
- **Everywhere:** every chosen thing in every style is marked this way and no other: tabs, seasons,
  chips, rows of a menu, places in Settings, pages of a reader, tiles of the Mosaic dock. Its words
  and signs glow, and no plate, tile or moving line appears behind or below them. In a list of
  choices the pointer and the keyboard bring the dim glow, and the keyboard adds a thin outline.
  The edge of a card, tile or picture answers the pointer and the keyboard only, never the choice. A
  row with several parts keeps a faint surface while the pointer is on it, never for being chosen.
- **Badges:** 18 px high with 11 px bold text, at the icon's top right corner; at the end of the row
  in a side bar with names.
- **Pressing the current link** glides the page back to its top. The page is not loaded again.

**More menu**
- 290 px wide, 20 px radius, 42 px rows, 62 % `paper` with a 28 px blur. It opens beside its button.
- Arrows move through the bar in visual order. On More, the arrow that points to the page opens the
  menu, and moving back past the row nearest the button closes it.
- Escape and Back close the menu before anything else and return the focus to More. The profile
  menu does the same with the profile picture.

**Tooltip**
- Shown when names are hidden: under the top bar, above the bottom bar, beside a side bar. Never
  while a menu or the notification panel is open.
- Gray-900 with a border, 12 px radius, 12 × 6 px padding, 14 px text.

#### 6.5.1.1 How to add a navigation look

A look draws the model and sends its commands. It holds no links, counts or page names of its own.

| File | Holds |
|---|---|
| `akaru-ui/ui/navigation/model.slint` | `Navigation`: `places`, `tools`, `others`, `more`, `current`, `current-link`, `profile`. `NavState`: what is open and where the menus attach |
| `akaru-ui/ui/navigation/frame.slint` | `NavigationFrame`, which every look inherits |
| `akaru-ui/ui/navigation/parts.slint` | Links, tools, profile, dock tile, full-window menu, drag area |
| `akaru-ui/ui/navigation/host.slint` | Mounts the bar or the look of the style, and the More menu |
| `akaru-ui/ui/home/top-fall.slint` | `TopFall`, the dark fall-off behind a look without a box. It becomes dense while the page is scrolled |
| `akaru-slint/src/navigation_look.rs` | `Look`: the edge and the order in which keys walk the links. `TOP_LINE` fits a line at the top |

The look of a style is the file `navigation.slint` in the folder of its [style](#6611-styles), which
exports `StyleNavigation`, and the field `navigation: Some(TOP_LINE)`, or its own
`Look { edge, stops, menu }`, in its Rust file. The build mounts the file; a style without one keeps
the bar. A test compares the two lists.

A look with words at the top left and tools at the right is complete with this:

```slint
import { TopFall } from "../../home/top-fall.slint";
import { NavigationFrame } from "../../navigation/frame.slint";
import { NavigationProfile, NavigationTools, NavigationWords, WindowHandle } from "../../navigation/parts.slint";
import { ShellLayout } from "../../settings-data.slint";

export component StyleNavigation inherits NavigationFrame {
    room: { top: 72px, buttons-middle: 36px };
    bar-height: 72px;
    fit: words.fit;

    TopFall { height: 110px; }

    WindowHandle {
        x: 0px;
        y: 0px;
        width: root.width - (ShellLayout.window-buttons ? 132px : 0px);
        height: 72px;
        drag => { root.drag(); }
        toggle-maximize => { root.toggle-maximize(); }
    }

    words := NavigationWords {
        x: ShellLayout.titlebar-leading + 24px;
        y: 17px;
        room: tools.x - self.x - 24px;
        chosen(key) => { root.open(key); }
    }

    tools := HorizontalLayout {
        x: root.width - self.width - (ShellLayout.window-buttons ? 134px : 24px);
        y: 17px;
        width: self.preferred-width;
        height: 38px;

        NavigationTools { chosen(key) => { root.open(key); } }
        NavigationProfile { }
    }
}
```

- **Room.** `room` says how much space the look takes at each edge. `ShellLayout` hands it to the
  pages, so no page knows which look is drawn. `buttons-middle` is the line of the window buttons,
  which the window draws itself.
- The window buttons stand on a small plate with the surface of the bar whenever a picture lies behind
  the top right corner (`PageArt.pictured`) or the page has scrolled under them. On a plain page they
  have no plate. A component that paints its own picture up there, as `HomePicture` does, says so in
  `PageArt.home-pictured`. A new page forgets it. A page that swaps its opening for something else
  without a new page, as Novels does for one novel or a full list, sets it back itself. A page that
  scrolls under the buttons reports it with `PagePlace.moved`.
- A look whose tools stand directly on the page puts `TopFall` behind them. It reaches deeper by itself
  over the picture of Home, and ends before the words of every other page. A style whose words start
  right under the navigation on Home as well sets `words-below`.
- **Menus.** `bar-x`, `bar-y`, `bar-width` and `bar-height` say where the bar is; the profile menu,
  toasts and the More menu attach to it.
- **Narrow windows.** `fit` is how many places are drawn. The others move into More, for the pointer
  and for keys. `NavigationWords` counts them itself from `room`.
- **An own menu.** `own-menu: true` replaces the More menu. Draw a `NavigationSheet` while
  `menu-presence` is above 0 and mark the entry whose key is `NavState.more-focus`. Pressing
  the `more` link opens it; Escape, Back and a click beside it close it.
- **Keys.** `Look.edge` is the side of the window the look sits at, which decides the direction to
  the page. `Look.stops` lists the links in the order they stand on the screen: `in_line` is places,
  More, tools, profile. `Look.menu` lists the entries of the open menu.
- **Scrolled pages.** `PagePlace.at-top` is false once the page is scrolled by more than 24 px.
  `RailPage` reports it; a page that scrolls under the navigation without it calls `PagePlace.moved`.
  Cinema hides its words then, until the pointer or the keys reach the navigation.
- **Shorter pages.** When a filter or a smaller window makes a `RailPage` end above the place
  that is shown, the page glides back to its new end. A place that could not be reached yet, such as
  a restored one on a page that is still filling, stays as it is.
- **Every link stays reachable.** A look shows all places, tools, the profile and More, or puts them
  in its own menu.

#### 6.5.1.2 Plugin tray

- In the rail, a 40 px wide vertical pill; in the top bar, a horizontal row.
- Its launcher opens a 300 px list where plugins are pinned and unpinned.
- Each pinned plugin's 32 px round icon opens a popover: gray-950, 12 px radius, 480 px wide by
  default, at most 560 px tall.

### 6.5.2 Segmented controls and tabs

Every switch comes from `components/tabs.slint` and takes its form from the style's `Look.tabs`:
`boxed` puts the words into a thin outlined capsule, `open` sets them free on the page with more room
between them. The chosen word glows and the others are dimmed, as [6.5.1](#651-navigation-bar) says
under "Everywhere". No pill, plate or line lies behind or under a word.

| Part | For |
|---|---|
| `Segmented` | a fixed set of choices that always fits: the parts of a page, a sort order, a setting |
| `SegmentedStrip` | the same switch where it can be wider than its place: the days of Live TV, the categories of a novel |
| `WordStrip` | the scrolling row on its own, for words with their own form: the seasons of a title, the qualities of a web video |
| `GenreChips` | genres, see [6.5.3](#653-genre-chips) |

- A switch is 42 px tall, with 16 px on both sides of a word. Its words are 14 px in a capsule and in
  the dense style, 16 px on the open page; the chosen one is 600 weight, the others 500.
- In the `open` form the first word stands exactly on the edge of the page's column.
- A row that can scroll keeps 20 px of room beside its first and last word and 8 px above and below,
  so the light of a word is never cut off. It scrolls only when its words need more space than there
  is, and it glides to bring the chosen or focused word into view.
- On Discover the switch is centred over the hero's bottom edge.
- On a title page the tabs follow the title's form: 16 px words in `Refined`, 22 px in `Cinema`, and
  words as large as a section heading in `Type`.

### 6.5.3 Genre chips

`features/media/_components/media-genre-selector.tsx`

- **Options:** "All" plus the genres.
- **Look:** 40 px tall words of 16 px with 16 px on both sides, centred in a horizontally draggable
  row with 8 px gaps and 16 px above and below.
- **Current chip:** 600 weight white text that glows. There is no fill and no border.
- **Placement:** on Discover's trending rail, between the header and the cards; in libraries,
  after the first list.
- **Akaru:** the chips come from the page's source: AniList genres for anime, the server's genres
  for a server library.

### 6.5.4 Banners

Every major page sits on a banner that fades into `background`.

| Banner | Height | Placement | Source |
|---|---|---|---|
| Home, dynamic | 400 px | fixed at the top, behind the content | `features/anime-library/_components/library-header.tsx` |
| Home, custom image | 480 px | fixed; at 20 % in its "discrete" variant | `features/anime-library/_containers/custom-library-banner.tsx` |
| Discover hero | 560 px image (480 px small) in a 448 px container | scrolls with the page | `app/(main)/discover/_components/discover-page-header.tsx` |
| Title page | 480 px (416 px "Smaller"); 320 px below 1024 | fixed | `features/media/_components/media-page-header-components.tsx` |

**Gradient stacks**

| Banner | Top | Leading edge | Bottom | Spill below |
|---|---|---|---|---|
| Home, dynamic | 80 px at 50 % | 20 % of the width at 70 % | 240 px (320 px below 1024) | 160 px |
| Home, custom image | 80 px at 40 % | 320 px at 70 % | 320 px | — |
| Discover hero | 160 px at 50 % | up to 1280 px, from 20 %, at 70 % | 320 px | 160 px |
| Title page | 128 px at 40 % | two masks that widen on hover over 500 ms | 70 % of the height, from `background` through 80 % at 30 % | — |

Below 1024 px the title page banner also has a 70 % dim over the whole image.

**Behaviour**
- **Home banner dimming:**
  - the banner dims to 5 % once the page scrolls past 100 px (700 ms);
  - it scales from 1.01 with the scroll (y × 0.0002) up to 1.03, the only parallax-like effect.
- **Title page banner dimming:**
  - 15 % past 100 px of scroll and 5 % past 300 px (300 ms);
  - with "Title page blurred background", it fades out and a fixed blurred copy at 10 % fades in.
- **Home banner image choice:**
  1. When cards scroll into view (half visible, 500 ms debounce), a random visible series is
     chosen, avoiding repeats.
  2. Hovering an episode card picks that card's artwork instead.
  3. Image changes wait 600 ms and fade in over 500 ms.
- **Clearing the banner:**
  - on Home, a 112 px spacer (160 px without the top bar) separates the banner from the content;
  - the home toolbar is pulled up 64 px under hero-style headers;
  - hero text starts at x 8 px, y 80 px, below the top bar.

**Akaru's pages**
- Home shows its artwork inside a card ([6.6.1](#661-home)). Behind the page lies only a soft, dark
  glow taken from the pre-blurred top of the shown artwork. It cross-fades with the slide.
- Libraries, library pages, Discover and Live TV use the full-width backdrop, fed by their own items.
- Album and artist pages use the title page banner.

**Placing pictures (`crates/akaru-framing`)**

Every picture that is cut to its frame is placed by what it shows: cards, banners, tiles, covers and
the artwork behind a page, in every style.

- **Looking.** A small network of 154,946 weights (310 kB, trained for this app) looks at each picture
  once, scaled to about 28 fields of 32 px. It marks the heads, drawn or photographed, and
  everything that is not background. It runs in plain Rust in 2 to 6 ms, on its own thread, and the
  answer is kept for 4,096 pictures (`framing.rs`). Banners and stills are looked at while they load and
  stand right from the start. A cover is looked at once it is cut to another shape, so it may move
  once while it still fades in.
- **Black bars.** Bars that belong to a banner or a still are cut off as it is loaded (`bars.rs`), so a
  film's letterbox never shows inside a card. A bar takes 1 to 26 % of a side, is black throughout and
  ends at a line of which at least 40 % is lit, so a night scene stays whole.
- **Heads.** A head is a patch above 0.7 with at least one field above 0.88. Patches that touch are
  told apart where the certainty between them drops.
- **Placing** (`place.rs`). One function tries the possible cuts and takes the best. In this order it
  counts: heads that are whole, no body with its head cut off, heads clear of the words, heads a
  little above the middle, and as much of the rest as fits. A picture without heads is placed by the
  things in it, and their upper part counts more than their feet.
- **Words.** A page says where its text lies on the picture with `WordsAt`: `corner`, `foot`, `side`
  or `above-shelves`. The last also says which share of the height the shelves leave in view, so the
  figure stands above them. Words that end by 60 % of the width move the subject into the space beside
  them. Words that leave less than 20 % free, such as `foot`, keep it in the middle.
- **Behind a page** (`compose`). A wide window may show the picture smaller than itself; the free side
  is filled by its blurred copy. The head stays below the navigation and above the shelves.
- **Upright covers behind a wide area** are never enlarged until only a chin is left. `behind: true`
  on `FillPicture` draws them as a soft, blurred version, made once and kept.
- **Use.** `FillPicture` for one picture and `TurningPicture` for one that changes. A raw `Image` with
  `image-fit: cover` stays only where the frame has the shape of the picture.

### 6.5.5 Hero

**Discover hero.** Shows one trending title at a time.

**Rotation**
- Every 12 s, with a 900 ms dimmed swap.
- Paused while hovered; restarted when a dash is clicked.
- Paused while the hero is scrolled away and while the window is hidden, covered or minimised. This
  holds for every banner, carousel and shelf that moves by itself.

**Dashes**
- Up to 12, under the top menu; hidden below 1024 px.
- 6 px tall, 2 px radius, 8 px apart.
- The current dash is 24 px wide in `muted`; the others are 12 px in `subtle` (gray-300 on hover).
- Changes take 300 ms.

**Metadata** (24 px padding and gaps), in order:
1. A 180 × 280 px cover (8 px radius, `md` shadow) that links to the title.
2. The title: revealed word by word, 30 px, at most two lines, at most 448 px wide.
3. Up to three genres (14 px / 600, gray-300).
4. A row with:
   - the audience score;
   - "Releasing now" with a signal-tower icon, in brand-200;
   - "N episodes released" or "N total episodes".
5. The synopsis: 14 px, in a 77 px scroll area at most 512 px wide.
6. A small rounded "Preview" button (gray outline) that opens the preview modal.

**Trailer.** After 1 s of hover, the banner becomes the muted trailer, scaled 1.8× (2.5× from
1536 px) to fill.

**Small windows.** Below 1024 px the hero is hidden.

**Continue watching hero.** When it is Home's first item:
- The same metadata block, plus an overlay episode card on the right: 300, 400 or 500 px wide from
  1024, 1280 and 1536 px.
- It rotates every 8 s, with dots.

**As built.** Libraries, library pages and Discover share one banner: the cover, the title, one line
("2016 · 2 seasons · Action, Horror"), at most two lines of description at 15 px, and one 44 px
button 20 px below them. A title without a cover has no cover box, and its text starts at the page
edge. The timer stops while the banner is hovered or focused, while the page is hidden, and with
reduced motion.

**Source.** Each Discover tab feeds the hero from its own catalog: AniList trending for Anime,
the movie and TV catalog for Movies & TV.

### 6.5.6 Poster card

`features/media/_components/media-entry-card.tsx` and `media-entry-card-components.tsx`

**Body**
- 3:4, 8 px radius; the image fills it and zooms to 1.1 on hover.
- **In rails:** each card is 200 px wide (250 px from 768), 8 px from its neighbours and 32 px
  below the rail's top.
- **In grids:** the column sets the width.

**Badges on the body**

| Position | Badge | Look |
|---|---|---|
| Top edge | progress strip | 4 px; gray-700 track; brand-400 fill while watching, gray-400 otherwise; absent when completed |
| Top left | library badge | amber-600 at 80 % with an amber-950 icon, 32 px tall; shown when the title has a local or server copy |
| Top right | airing badge | 28 px, signal-tower icon; indigo-500 while releasing, zinc before release |
| Bottom left | progress, "10/12" | the total in `muted`, on zinc-950 at 40 %, 28 px tall, outer corners square |
| Bottom left, above progress | unwatched or unread count | optional |
| Bottom right | user score | [6.4.3](#643-scores) |
| Bottom centre | missing episodes | pulsing |

**Below the body** (8 px top padding, 4 px gaps):
- the title, in two lines;
- a "Season Year" line in `muted`.

**Adult titles** are veiled (radial purple and blue with a 12 px grid) when blurring adult content
is on.

**Skeleton.** 250 × 350 px, gray-900, 8 px radius.

**As built.** 2:3 artwork about 190 px wide with a 12 px radius. The title is 15 px / 600 and the line
below it 13 px in muted ink. Hovering zooms the artwork to 1.02 and fades in a play sign. Artwork
fades in once and does not flash when a card scrolls back into view.

**Hover popup** (from 1024 px, pointer only)
- Grows over the card to 103 % × 105 % (offset −1.5 % and −5 %): 11.2 px radius, `popup` fill,
  white 5 % border, drawn above the neighbouring cards.
- Fades in over 150 ms. It exists only while hovered, with a 35 ms close delay.
- Contents, top to bottom:
  1. The picture that suits the frame: the cover in a tall one, the banner in a wide one or when
     there is no cover, with:
     - the progress strip, the airing badge (with a tooltip) and the progress badge;
     - after 1 s of hover, the muted trailer playing over it, cropped to fill;
     - underneath, an 80 % fade into the popup colour.
  2. The title, centred: 14 px (16 px from 1024), two lines, brand-100 on hover.
  3. The alternative title: 12 px, `muted`.
  4. A calendar line, "Season Year - FORMAT": 14 px, `muted`.
  5. A full-width small gray-subtle button: "Watch", "Continue" or "Start reading".
  6. A next-episode line, such as "Episode N in 3 days": 12 px.
  7. The list status when the user is not watching it: 12 px, `muted`.
  8. A footer: lock files (library titles only), the list editor and the audience score.
- **Akaru adds** one line when the title has copies: the sources it can play from, such as
  "Local · Plex · Link: Desktop" (12 px, `muted`).

**Context menu** (right-click or long press)
- Built from the title's `MediaAction`s ([part 1, section 1.4](1-architecture-and-ffi.md#14-state-commands-and-views)).
- Order: "Preview", "Add to playlist", "Open in Library Explorer", then plugin items.

### 6.5.7 Grids

`features/media/_components/media-card-grid.tsx`

**Columns**

| Width | Columns |
|---|---|
| default | 2 |
| from 768 px | 3 |
| from 1080 px | 4 |
| from 1320 px | 5 |
| from 1750 px | 6 |
| from 1850 px | 7 |
| from 2000 px | 8 |

- Gaps are 16 px. Pages have no maximum width, so wide screens reach 8 columns.
- Grids are virtualized by row in both frontends; Seanime starts virtualizing above 48 items.
- An empty grid shows the empty state ([6.5.14](#6514-empty-loading-and-error-states)) with
  "Nothing to see".

### 6.5.8 Episode card and episode row

**Episode card** (`features/anime/_components/episode-card.tsx`)

**Image and overlays**
- **Image:** 2:1, 12 px radius; scales to 1.02 on hover.
- **Hover veil:** from 768 px, gray-950 at 60 % with a play glyph at 50 %.
- **Top-left availability badge:**
  - for torrents: "Torrent available", "Checking torrents", "Waiting for torrent" or
    "Availability unknown";
  - Akaru uses the same badge for its other sources, such as "On Plex" or "Downloaded".
- **Bottom edge:**
  - a 4 px resume bar (`brand` on `subtle`);
  - "{N}m left" in `muted` at the bottom right.

**Below the image**
- The episode title: one line, 18 px / 600 from 768, 80 % of the width.
- An episode line:
  - "Episode 10" (20 px / 500 from 768);
  - " / 12" at 40 %;
  - "- Title" in `muted`;
  - the length, such as "24m", at the right.
- The "10/12" on episode cards is this text, not a badge.

**As built.** The picture is 16:9 with a 12 px radius and no veil. It carries a thin progress bar and
"15m left". Below it are the series title at 15 px / 600 and "S2 E2 · Golden Light" at 13 px. The
whole card, including both lines of text, is one target with the pointer hand.

**Variants**
- **Legacy layout** (a setting): the text sits over the image with 12 px padding.
- **Spoiler mode:** the image is blurred or replaced by the cover, and the title is hidden.

**Episode row on the title page** (`features/anime/_components/episode-grid-item.tsx`)

**Row**
- 8 px radius, 12 px vertical padding, 48 px of space at the trailing end.
- Watched rows sit at 25 % opacity until hovered.
- The selected row has a `brand` border.

**Thumbnail**
- 144 × 112 px (176 × 128 from 1024), 8 px radius.
- Scales to 1.05 on hover, with a play overlay.

**Text**
- A "Filler" tag in orange-800 where it applies.
- The title: 18 px / 500, gray-300, two lines.
- The summary: 14 px, `muted`, two lines.
- The file name: 12 px at 75 %.

**Actions** at the top right: lock, a "more" menu and an info popover.

**Akaru** adds source badges ([6.5.17](#6517-components-akaru-adds)).

### 6.5.9 Rails

Built on Seanime's carousel (`components/ui/carousel/carousel.tsx`).

**Layout**
- Aligned to the start. Media rails drag freely, with momentum.
- Spacing: 16 px between episode cards; 32 px between posters, with 24 px side padding.
- Episode card widths:

  | Width | Normal | Smaller (setting) |
  |---|---|---|
  | from 768 px | half the rail | half |
  | from 1024 px | half | a third |
  | from 1536 px | a third | a quarter |
  | from 2000 px | a quarter | a fifth |

**Autoplay**
- Advances every 5 s, or 8 s for Continue watching.
- Pauses on hover, including hovering the dots.
- "Disable carousel auto-scroll" turns it off.

**Dots** (from 768 px)
- At the top right, 32 px above the rail.
- 20 px hit areas around bars that are 8 px tall, growing to 12 px on hover.
- Gray-600 at 50 %; the current dot is white; changes take 300 ms.
- Above 30 positions, round gray-outline arrow buttons replace the dots.

**Input**
- On desktop, cards show the pointer hand and a click opens the card. Moving more
  than 4 logical pixels selects the dominant axis and cancels the click for the rest of the gesture.
- A horizontal pull shows a grabbing cursor and moves the strip one pixel for every pixel of
  movement beyond the threshold. Dragging works across the artwork, captions, gaps and open
  poster previews. The preview closes during movement and the poster stays in its place.
- The strip stops at either end and responds immediately when the pointer reverses. A quick
  release coasts for up to 220 ms. Reduced motion, a pause before release, or a cancelled drag
  stops the strip immediately.
- A mostly vertical pull or wheel gesture scrolls the page. Horizontal wheel and trackpad
  gestures and Shift + wheel scroll the rail by the reported distance, including fractional pixels.
- Keyboard and TV focus reveal the selected card. Episode and poster rows remember their
  offsets independently in browsing history.

- Hovering a rail shows round arrows at its sides. One click glides a whole number of cards.

**Windowing.** Rails are windowed in both frontends ([part 1, section 1.9.2](1-architecture-and-ffi.md#192-slint-linux-windows-android-android-tv)).

### 6.5.10 Section headers

From left to right:
1. a 30 px / 700 heading;
2. optionally, a count in `muted`, 12 px after it;
3. a spacer;
4. actions: a gray menu button, or extra-small links such as "Show all".

**As built.** A page has one 30 px / 700 heading, `PageHeading`, which stands at the same place on
every page: `PageLayout.heading-top` under the bar and `PageLayout.heading-height` high. Discover has
its tabs on that line instead. A page with a picture at the top has its heading under the picture.
The switch between the parts of a page is always the outlined `Segmented` capsule. Shelves have a 22 px / 600 heading with 14 px to
their cards. A small chevron follows the heading when it opens a list.

### 6.5.11 Buttons and badges

`components/ui/button/button.tsx`, `components/ui/badge/badge.tsx`

| Size | Button height, padding, text | Icon button |
|---|---|---|
| xs | 24 px, 8 px, 12 px | 24 px |
| sm | 32 px, 10 px, 12 px | 32 px |
| md | 36 px, 12 px, 14 px | 36 px |
| lg | 40 px, 16 px, 14 px | 40 px |
| xl | 48 px, 24 px, 16 px | 48 px |

**Buttons**
- **Base:** fully rounded unless `rounded` is off, 500 weight, `press` motion.
- **States:** a 1 px focus ring in white at 40 %; disabled buttons at 50 %.
- **Intents:** primary, warning, success, alert, gray and white. Each comes plain, outline,
  subtle (a 10 % tint, 20 % on hover), link and basic.
- **The ones used most:**

  | Intent | Look |
  |---|---|
  | white | black text on white |
  | white-subtle | white at 15 % |
  | gray-subtle | — |
  | gray-outline | a gray-400 border at 20 % |
  | primary-subtle | `brand` text on brand-50 at 10 % |

**Badges**
- Full pills; 600 weight; wide tracking.
- Heights: 19.2, 24, 28 and 32 px.
- **Soft intents:** the hue's 300 shade as text, on a 10 % fill, with a border in the 500 shade at
  40 %.
- **Solid intents:** indigo, green, orange, blue, red-400, gray-700 and zinc.

### 6.5.12 Overlays

| Overlay | Spec | Source |
|---|---|---|
| Modal | <ul><li>Scrim: black at 80 %.</li><li>Panel: `paper`, 512 px wide by default, 24 px padding, 16 px radius, white 5 % border, extra-large shadow.</li><li>Close button: at the top right, 16 px in.</li><li>Title: 20 px / 600.</li></ul> | `components/ui/modal/modal.tsx` |
| Drawer | <ul><li>Panel: `paper` with 24 px padding.</li><li>From 1024 px it floats 10 px inside the window, with a 12 px radius.</li><li>Widths: 384, 448, 672 or 1024 px, or full.</li><li>Slides in over 500 ms, from the right by default.</li></ul> | `components/ui/drawer/drawer.tsx` |
| Bottom sheet | `background`, 16 px top radius, a border on every side except the bottom, 96 px from the top | `components/vaul/index.tsx` |
| Popover | 288 px, 12 px radius, border, `paper`, 16 px padding | `components/ui/popover/popover.tsx` |
| Hover card | 256 px, 12 px radius, `paper`, 16 px padding, 8 px offset | `components/ui/hover-card/hover-card.tsx` |
| Menu | <ul><li>Panel: at least 192 px wide, 12 px radius, border, `paper-lighter`, 8 px padding.</li><li>Items: 8 × 6 px padding, 8 px radius, 14 px text, `subtle` when focused; 18 px icons with an 8 px gap.</li><li>Group labels: 14 px / 600, `muted`.</li><li>Separators: 1 px, `border`.</li></ul> | `components/ui/dropdown-menu/` |

**Apple platforms**
- Menus and context menus are native.
- Sheets use native detents.
- The drawer and bottom-sheet shapes above apply on macOS and iPadOS.

**Title preview modal** (`features/media/_containers/media-preview-modal.tsx`)
- 1280 px wide, on `background`.
- Contains the title page header, masks included.
- "Open page" and external links.
- Round back and close buttons at the top right.

### 6.5.13 Toasts and status

**Toasts** (`components/ui/toaster/toaster.tsx`)
- Top right, at most four at a time.
- 12 × 16 px padding, 12 px radius, a border, 14 px / 500 text.
- One fill per kind, each with that hue's 100 shade as text and a border in its 700 shade at 50 %:

  | Kind | Fill |
  |---|---|
  | success | green-800 |
  | warning | orange-800 |
  | error | red-800 |
  | info | blue-800 |

- Action buttons sit on `subtle`, with an 8 px radius.
- Toasts animate over 200 ms.
- The core pushes toasts as events.

**As built in Slint.** Toasts and the notification panel use one calm card: a sign in the colour of
the kind, white text and no coloured fill. `Notifications::push` writes every message the same way:
it starts with a capital letter (except the names akaru and mpv) and a single sentence has no
full stop. Three toasts show at once, the rest stay in the panel.

**Announcements** take one of three forms:
- a banner along the bottom;
- a dialog;
- a toast that stays until dismissed.

**Background tasks**
- A status card at the bottom right: 16 px in, at most 400 px wide, reading "{p}% - {status}".
- A 4 px progress bar along the top of the window.
- For work with no known length, an indeterminate 4 px bar.
- Akaru uses these for scans, syncs, downloads starting and extension installs.

### 6.5.14 Empty, loading and error states

**Empty and error states**
- An illustration at 128 px.
- A 24 px / 600 title ("Oops!" by default).
- The message.
- An optional warning-subtle "Retry" button.
- Seanime's illustration is a One Piece character, which Seanime has no right to license. Akaru
  uses its own illustration.

**Skeletons.** Pulsing `subtle` blocks with an 8 px radius that match the real layout, such as:
- Home: a 48 px title bar, then 352 px poster blocks in grid columns;
- the title page: the 480 px banner, the cover and title bars.

**As built (Slint).** Every page says what is wrong with one `Notice` (`components/empty-state.slint`):
a kind (`loading`, `empty`, `no-match`, `failed`, `offline`, `setup`), a sentence, one line of help
and one action.

- A page with nothing else to show draws it as `PageNotice`: a 64 px round icon, a 20 px sentence, the
  help and one button, centred in the free room. Headings and shelves of a source without content are
  not drawn.
- When only a part failed, the rest of the page stays and the part becomes a 52 px `NoticeLine` with
  the same sentence and button.
- The button and the notice row for the keyboard and controller both call `Notices.act`. **Try again**
  loads the source again; a controller that can reload less than its whole page does so in `retry`.
- The words never name a protocol, a code or an error. `pages/notice.rs` writes the cause to the log,
  which **Recent logs** in Spotlight shows.
- While loading, the shapes in `components/waiting.slint` take the room of the real cards and do not
  move. Manga and Novels draw the opening and shelves of the chosen style while `Feed.waiting` is
  true; `WaitingWords` and `QuietHeading` in `components/quiet.slint` stand in for their words, so
  the page keeps its places when the titles arrive.

**App start and route loading**
- Seanime's pulsing 100 px logo, over an animated gradient with a word-by-word reveal, becomes the
  Akaru mark with "S a t r a".
- It appears only after 200 ms, so cached pages never flash it.

### 6.5.15 Spotlight

Spotlight is the quick launcher. Open it with Ctrl+J (⌘J on macOS), with Q or S outside text fields
and the player, or with the search button in the navigation. The keys can be changed in Settings →
Keyboard shortcuts. S on the Search page goes to that page's own field instead.

- **Form.** The floating bar widens into the search field, its links fade out, and a second panel
  drops out below it. Closing runs the same movement back, and either can be interrupted halfway
  (`Tokens.motion-spotlight`, 260 ms). With the navigation at the left, right or bottom, hidden, or
  drawn by a style of its own, the field fades in at the top centre. It is 860 px wide at most.
- **Empty.** Continue watching stands as a row of five covers, the last five searches as one line of
  words below. There is nothing else to read through: every page and setting is found by typing its
  name or `/go`.
- **Typing.** The covers show the titles found. Below them stand at most four pages or settings and
  two extensions that fit the words, in two columns. A place whose whole name was typed is chosen
  first.
- **Results.** The library answers at once. Other sources are asked 250 ms after the last key. The
  covers of the last answer stay until a new one is there, and late answers are added behind what is
  shown, unless a source finds the exact title and nothing was selected yet. While an answer is
  still missing, Enter searches for the text instead of opening an old cover, and the action shown at
  the foot changes with it.
- **Actions.** A bar at the foot always says what the keys do now: at its left the actions of the
  chosen cover or row, such as Resume and Details, at its right those that are always there, such as
  Search everywhere and Advanced search. They can be clicked and reached with the arrows.
- **Chosen.** The name of the chosen cover, row, word or action glows like everywhere else. The
  cover the keys stand on also gets a brighter edge. The choice stays with its title when later answers move the rows,
  and a cover that no longer fits after the window got narrower cannot be chosen.
- **Reach.** The words All, My library, Anime, Manga and Music appear once a title is typed and limit
  the search. Tab moves through them. Narrow windows show the chosen one only.
- **Commands.** `/` lists them: `/search`, `/anime`, `/manga` and `/library` search with that reach,
  `/advanced` opens the advanced search, `/go` lists pages and settings, `/logs` shows recent logs,
  `/reload` reloads the page, `/spoilers` turns spoiler protection on or off, and `/magnet <link>`
  sends a link to the torrent client. A pasted magnet link offers the same.
- **Links.** A pasted web address turns the panel into one card. It says "Looking up the link" and
  names the site at once, then shows the picture, title, uploader, size and length with the
  qualities as a line of words. The best quality the window can show is chosen; one picked by hand
  is used for the next links too, until the app closes. Enter plays, Shift+Enter downloads, left and
  right change the quality. A video that was saved before says "In Downloads" and leads there. A
  playlist or a channel gets a smaller card with its videos as rows below: the actions of the card
  are for the first one and for all shown, those of a row for that video. A long list names its
  number, "Download the first 100". The videos of a list take the best quality the window can show.
  A link that cannot be used gives its reason and offers Try again or Open in browser.
  `/link <address>` does the same. An address may be written without `https://` when it has a path,
  so titles such as "Fate/Zero" stay a search. Where the answers come from is described in
  [2.6.6](2-core-subsystems.md#266-pasted-web-links).
- **Keys.** Arrows move as things stand on screen, from the covers through the rows to the actions.
  Enter does the shown action, Shift+Enter opens Details, Ctrl+Enter (⌘Enter) opens the Search page.
  Escape clears the text first and closes next.

`pages/spotlight.rs` holds the behaviour and `ui/search/spotlight.slint` the drawing. The parts of
each: `choice.rs` what can be chosen and what it does, `places.rs` pages and settings, `travel.rs` the
way of the arrows, `command.rs` the commands, `link.rs` pasted links; `spotlight-data.slint` the data
between both sides, `spotlight-parts.slint` covers, rows, words, the link card and the bar.

### 6.5.16 Settings rows

`app/(main)/settings/_components/settings-card.tsx`

**Section header**
- A brand-tinted icon box (from brand-500 at 10 %) with a 24 px brand-400 icon.
- A 20 px / 600 title and a `muted` description.

**Cards**
- `paper` from 1024 px, with a 12 px radius.
- 2 px dividers in gray-700 at 40 %.
- Rows have 12 px padding and turn gray-900 on hover.

**Saving**
- A white rounded "Save" button that pulses while there are unsaved changes.
- From 1024 px, a floating "You have unsaved changes." card at the top right.

### 6.5.17 Components Akaru adds

Built from the parts above, for domains Seanime does not have:

| Component | Built from | Spec |
|---|---|---|
| Source badge | soft badge | One per copy of an episode: "Local", the server's name, or a Link device's name. The default source comes first. |
| Source row | torrent result card | One row per source in the "Play from" drawer. The selected row has a brand-200 border. Contents:<ul><li>the source kind's icon in a 96 px box;</li><li>quality badges: resolution, HDR, codec, audio;</li><li>size;</li><li>server or provider;</li><li>availability.</li></ul> |
| Library tile | episode card | 2:1, with the library's artwork, its name and item count, and the server's name in `muted`. |
| Square card | poster card | 1:1, for albums, artists and playlists, with the title and artist below. |
| Track row | episode row | 54 px tall: number, title, artists in `muted`, duration. The name of the playing track glows. |
| Guide cell | Schedule day cell | Ink at 4.5 %, 10 px radius; the title at 15 px / 600 and the time at 13 px in `muted`. The programme on air is ink at 9.5 %. |
| Channel tile | poster card | A 16:9 logo plate on `paper`, a number badge at the bottom left, and a "Now" line below. |
| Download row | torrent list row | Title, part, status in words, a 4 px progress bar, speed and time left, in a flat box. Red only when it failed. |

## 6.6 Pages

Pages with a Seanime counterpart keep its anatomy. Each entry below gives that anatomy briefly
and then what Akaru changes.

Unless noted, a page has:
- 16 px padding, or 32 px from 640 px;
- 32–40 px between sections.

### 6.6.1 Home

Home is a list of items that the user arranges (`features/home/home-screen.tsx`). Akaru stores
the list per profile, in the core. `HomeLayout` is an ordered list of typed `HomeItem` values
with a library-source choice. Configurable entries carry their filters, title identity, or
server hub identity. The synthetic home facade exposes the layout alongside its available rails.

**Item types**

| Kind | Items |
|---|---|
| Seanime's | <ul><li>Continue Watching</li><li>Continue Watching hero</li><li>Anime Library, as a grid or a rail, by status</li><li>My Lists</li><li>Local Anime Library</li><li>Upcoming Library Episodes</li><li>Aired Recently</li><li>Missed Sequels</li><li>Schedule calendar</li><li>Library stats</li><li>Discover hero</li><li>Anime and manga rails with filters</li><li>Continue Reading</li><li>Manga Library</li><li>Centred title</li></ul> |
| Akaru's | <ul><li>**Server hub:** any server hub, such as Next up, Recently added in a library, recommendations or collections.</li><li>**On now:** Live TV channels as channel tiles.</li><li>**Recently played:** music, as square cards.</li><li>**Downloaded:** titles available offline.</li></ul> |

**Continue watching** merges every source into one card per title:
- local files;
- server progress;
- Link devices;
- tracker progress for streamed titles.

**Default layout**
1. Continue watching.
2. Anime Library, as a grid of watching, paused, planning, completed and dropped titles, when
   AniList or a local library is linked.
3. Next up and Recently added for each server library, when servers are connected.

**Header.** The first item picks it:

| First item | Header |
|---|---|
| Continue watching | the dynamic banner |
| Discover hero | the Discover hero |
| Continue watching hero | the Continue watching hero |

**Toolbar.** Right-aligned, with 16 px padding and 4 px gaps:
- view switch;
- Library Explorer;
- playlists;
- Refresh or Scan;
- "Review matches (N)", which is Seanime's bouncing "Resolve unmatched" and opens Match inbox;
- Home settings;
- more.

**Spacing and lists**
- Items are 32 px apart.
- Library lists are headed "Currently watching", "Paused", "Planning", "Completed" and "Dropped".
- Genre chips follow the first list.

**Home layout editor.** A 1024 px modal with a 24 px radius, containing:
- the choice of library source;
- the reorderable item list (rows in gray-800 at 50 %, 12 px radius). Seanime allows dragging
  only on desktop. Akaru allows reordering on every form factor, with move-up and move-down
  buttons on TV and touch;
- available items, each with "Add";
- a "Configure" modal for each item.

**Empty Home**
- "Your home screen is empty".
- The next step: connect a server, link AniList, or add a library folder.
- "Trending now" below.

**As built: layout.** Home has no page heading.
- **Slides.** A card with a 26 px radius fills the content width, and the neighbouring slides show at
  both edges at 45 %. Its height is 27.2 % of its width, at most 44.6 % of the window and never below
  256 px. It holds the title, one line of facts, two lines of description, a white "Resume S1 E4" or
  "Play" button, "Details" and the dots. Slides glide on drag, horizontal wheel, a click on a
  neighbour, the arrows, the keyboard and a timer. The timer stops while the card is hovered or
  focused, while the page is hidden, and with reduced motion. Hovering a shelf card does not change
  the slide. Without any artwork the shelves start at the top.
- **Tools.** One round button at the right end of the first shelf heading opens a small menu: Pick for
  tonight, Smart shelves, Playlists, Queue and Change Home. Manga and Novels put their own buttons in
  the same place. A style that opens with the first shelf itself, as Today and Big type do, puts
  the tools at the top right instead, so that they never stand below what they change, and lists
  them first in `order`.
- **Shelves.** They are 34 to 36 px apart and are updated in place, so a refresh never rebuilds the cards
  that stay. A loading shelf keeps the room of its cards.
- **Entrance.** The slides and then the shelves appear in order, once per visit.
- **No sources.** One card offers connecting a media server, adding a folder or connecting AniList.

**As built: content.** Today starts with Continue watching, Next up, Recently added, and Airing next.
Customize stores the order and visibility of those rows per profile. Continue watching uses
the connected servers' resume items and the next episode of every show that was watched in the
last 14 days, newest activity first. Next Up keeps the servers' other next episodes. Plex gives
an unstarted episode no date, so the date its show was last watched stands in for it. Leaving
the player hands the position to the server before the next page loads, for at most two seconds.
An open Home asks the servers again every five minutes while its window has the focus, and when
the focus comes back after a minute or more; only cards that differ are replaced. Spotlight asks
for its own covers when it opens over another page. Airing next shows the nearest
upcoming episode per series, in local time. It prefers tracked Schedule releases and uses
Discover's public AniList schedule when there are no eligible matches, except in Dub Only
mode. Selecting a poster opens the title. Offline Home can show saved upcoming releases;
a failed refresh offers a retry rather than claiming that nothing is scheduled.
Playlists browses the connected servers' playlists.
Playing a playlist starts its first item and replaces the remaining queue, with optional
shuffle. Queue also exposes Play next and Add to queue.

#### 6.6.1.1 Styles

A style is a complete look: how Home is composed, how the navigation is drawn, which form the title
page has and how large headings are. Colours stay with the theme. Floating is the default, and what
the "As built: layout" notes above describe. People pick a style in Settings, Look and feel, or with
"Change style" in the Home menu.

Every style shows the same data. The person's order of sections, hidden sections, the Home menu with
its panels, first steps, loading, empty and offline states come from the shared parts, and no style
asks a server for more than Floating does. The chosen style is stored as its key. A key that no
longer exists shows Floating, and the setting is kept until the person picks again.

| File | Holds |
|---|---|
| `akaru-ui/ui/styles/<key>/home.slint` | `StyleHome`, the layout shared by Home, Manga and Novels |
| `akaru-ui/ui/styles/<key>/navigation.slint` | `StyleNavigation`, if the style draws its own [navigation](#6511-how-to-add-a-navigation-look). Without it the usual bar is shown |
| `akaru-slint/src/styles/<name>.rs` | `STYLE`, the description of the style |
| `akaru-slint/src/styles.rs` | The `styles![...]` list, in the order of the picker |
| `akaru-ui/ui/home/parts.slint`, `feature.slint` | What the styles share: frame, scrolling page, shelves, Home menu, full picture, title block |

`akaru-ui/build.rs` finds the folders and writes the components that show them. No other file names a
style.

Home, Manga and both Novels tabs mount the same style. `home/feed.slint` supplies the current
feature, shelves, focus section and actions to `HomeFrame`. The tools beside the first shelf open
Home settings, Books, or the novel tabs, search and providers. The page keeps its own scroll position.
A style folder without a `home.slint` uses `home/carousel-page.slint`.

An opening shows the wide banner of a title. Reading often has none: the opening then fills with the
enlarged, darkened cover and shows the whole cover beside the text. `TurningPicture`
(`components/picture.slint`) crossfades from one picture to the next and darkens it with `dimmed`.
`FeatureCover` (`components/hero.slint`) is the framed cover. It stays mounted, follows `shown`, and
waits 350 ms before it appears, so a banner that is still loading never flashes a cover first. Give
both the values `portrait` and `artwork` from `FeaturePanel` or `Feed` rather than comparing sizes in
the style.

A title page without a banner gets its backdrop from the cover: `HeadBackdrop` takes `cover` and
`bannerless`, and `PictureFraming.widen` cuts a soft 16:9 picture out of the cover around its subject.
A page sets `bannerless` once it knows that no banner will come, so a cover never flashes in front
of one.

The heading of a shelf that leads somewhere is a `RailHeading`, or a `RailLink` behind the style's own
heading text (`home/heading.slint`): an arrow, one keyboard stop and one press. `Feed.lists` says which
shelves have a list and `Feed.open-list` opens it, so a new kind of list needs no change in a style.
Escape closes the list and gives the focus back to the heading that opened it.

Reading uses saved positions and the most recent chapter lists for the active profile. It can show
unread chapters without querying a provider for every cover. A title with no selected source opens
Details. A title with a source can start or resume in the reader.

**How a style is checked**

`home_manga_and_novels_match_in_every_style` compares the opening frame, the first shelf and the
tools with full shelves and with a single title. `review_reading_styles` writes the same scenes
under `AKARU_REVIEW_SHOTS`.

`every_style_draws_every_page_regular` and `_compact` walk every style over every page at 1440 × 900
and 1024 × 640. A page must draw something, keep its labelled parts inside the window, come to rest,
and stay still when motion is reduced. A new style is included as soon as it is in the list.

`every_style_sheets_regular` and `_compact` are ignored tests that write pictures into the folder
`AKARU_SHEETS`: `<key>-<width>.png` with all pages side by side, and `<key>-<width>/` with each page
in full size. `AKARU_REVIEW_STYLE=poster,cinema` limits all four to those styles.

What the app draws for itself, the glow, the place of a picture in its frame and the size of a
backdrop, is connected to a window by `drawing::connect`. The app and every test window call it, so
a picture from a test shows what the app shows. The app studies pictures behind the scenes
(`Placing::Behind`), a test at once (`Placing::AtOnce`).

**How to add a style**

1. Create `akaru-ui/ui/styles/plain/home.slint`:

   ```slint
   import { HomeFrame, HomeScroll, HomeShelves, HomeTools } from "../../home/parts.slint";
   import { ShellLayout } from "../../settings-data.slint";

   export component StyleHome inherits HomeFrame {
       tools-top: tools.y + page.content-y;

       page := HomeScroll {
           content-y <=> root.scroll;
           width: root.width;
           height: root.height;
           content-height: column.y + column.preferred-height + 40px + ShellLayout.bottom-overlay;

           column := HomeShelves {
               x: root.column-x;
               y: ShellLayout.page-top + 16px;
               width: root.column-width;
               page-width: root.width;
               reveal(top, height) => { page.reveal(column.y + top, height); }
               pan-page(delta) => { page.pan(delta); }
           }

           tools := HomeTools {
               x: root.column-x + root.column-width - self.width;
               y: column.y - 4px;
           }
       }
   }
   ```

2. Create `akaru-slint/src/styles/plain.rs`:

   ```rust
   use super::{Block, Stops, Style};

   pub(super) const STYLE: Style = Style {
       key: "plain",
       name: "Plain",
       line: "Only your shelves",
       preview: &[
           Block(6.0, 14.0, 88.0, 32.0, 0.3),
           Block(6.0, 56.0, 88.0, 32.0, 0.3),
       ],
       order: |stops| {
           Stops {
               feature: None,
               ..stops
           }
           .stacked()
       },
       ..Style::PLAIN
   };
   ```

3. Add `plain` to the `styles![...]` list in `akaru-slint/src/styles.rs`.

The folder is named like the key. A key with a hyphen (`big-type`) has a file with an underscore
(`big_type.rs`). The tests walk every style in the list, so a new one is covered without writing tests.

**How to remove a style**: delete its folder, its Rust file and its name in the list.

**What a description can say.** Everything after the name, the line and the preview is optional.

| Field | Meaning |
|---|---|
| `preview` | Blocks of the small drawing in the picker: x, y, width and height in percent, then brightness |
| `order` | The rows in the order the arrow keys walk them. `Stops` has the feature, the Home menu, the shelves and `lead`, the number of titles the style shows as its lead (`HomeData.lead-count`) |
| `step` | Where one key press goes when the rows do not lie below each other: `Usual`, `Stay` or `To` a row and item |
| `follows` | The artwork follows the focused title or the one given to `HomeData.follow(id)`, after a pause of 140 ms. The last picture stays until the next one is there |
| `navigation` | The side and key order of the navigation the style draws |
| `look` | How the whole app looks in this style. What it leaves out is the look of Floating (`..Look::FLOATING`) |

**What a look decides.** `Look` in `akaru-ui/ui/styles.slint` holds the values of the chosen style. The
shared parts in `components/` read it, so a page follows a style by using the shared parts and never
asks which style is shown.

| Field | Meaning |
|---|---|
| `card-corner`, `panel-corner`, `row-corner`, `control-corner` | Corners; a control corner of 999 px is a pill |
| `surface` | Groups, rows and text cards: `glass` with a thin edge, `tile` in one flat tone, `line` with rules between rows, `bare` |
| `control` | Buttons and fields: `pill`, `block`, or `plain` without a box. The main action stays filled |
| `tabs` | Whether tabs stand in a thin frame (`boxed`) or free on the page (`open`). The letters of the chosen one glow in both |
| `heading`, `page-size`, `page-weight`, `page-tracking` | The head of a page. With `masthead` the navigation prints the title |
| `section`, `section-size`, `section-weight` | Headings of shelves and groups |
| `spacing`, `page-margin`, `card-size` | Factors on the distance between sections, the page margin and the person's own card size |
| `grid-gap`, `row-height` | Distance between cards and the least height of a row |
| `caption`, `lift` | Text of covers, and what a card does under the pointer. With `hover` a cover without a picture keeps its name in view, and music always has its names below |
| `episodes` | Lists of episodes and chapters: `columns`, `cards`, `numbered` or `table` |
| `backdrop`, `backdrop-strength` | Artwork behind pages: `top` in the upper part, `full` in the whole window, `none`, or `plate` as a framed picture in the opening of a title page. The person's own switch wins over artwork behind a page |
| `title-form`, `player-form` | The header of a title page and the player controls |

**What a page is built from.**

| Part | Use |
|---|---|
| `PageBody` | The page margins, the space under the bar and the distance between sections |
| `PageHeading` | The head of the page and its buttons |
| `ShelfHeading`, `CountHeading` | The heading of a shelf or group, with a count when it has one |
| `NotedHeading` | The same heading with a short note beside it, such as "Today" |
| `Surface`, `Row` | A card or group, and one line of a list |
| `Tag`, `Thumb` | A short state in words, and a small cover or icon with a stand-in picture |
| `PagePanel`, `Modal`, `SheetTitle` | A panel beside its button, a dialog, and the title of either |
| `EmptyState`, `WaitingRows` | Nothing to show, and still loading |
| `ProgressLine` | A thin line for how far something has come |
| `ChapterLine`, `ChapterForm` | One chapter of a manga or novel, as a table row, a card or a numbered line |
| `BarButton`, `SettingsCard` | A button in the bar of a reader, and a group in its settings |

Content in a `Surface` or `Row` is indented by `Surfaces.inset`, which is zero in a style without
boxes, so that text there starts level with its heading.

A style with ruled sections draws a `SectionRule` above each heading. Where the section is as wide as
the page, the line runs on to both edges of the page (`PageLayout.reach`), like the lines of the top
bar, so that it never stops in the open. Inside a narrower column, and between the rows of a list, a
line is as wide as what it divides.

The bar, menus and settings of the manga and book readers follow the style. The paper, the text and the
page do not: they keep the settings of the reader. The TV guide takes its row height from
`LiveTvData.guide-row`, which follows `row-height`; Rust reads it from there to place the programmes.

#### 6.6.1.2 Mosaic

Home is one wall of tiles of different sizes, and the navigation is a dock of the same tiles.

- **Layout.** `board::arrange` in `akaru-slint/src/styles/mosaic/board.rs` computes every tile from
  the width, the window height and what each tile holds. It puts tiles into bands. In every band the
  widths fill the row and all columns end on the same line, so no number of sections and no window
  size leaves a hole. Slint only draws the places it gets back through `MosaicData.arrange`.
  A shelf of more than two covers gets a row of its own when the whole wall then fits in the
  window; otherwise the first shelf shows two of its covers beside the large tile. The large tile
  then grows or shrinks (340 to 680 px) so that the wall ends just above the dock.
- **Order.** Shelves keep the order chosen in the Home settings. The first shelf with episodes is the
  large tile. Without one, the featured title is.
- **Own tiles.** Three small tiles fill gaps beside the shelves: finished in the last 7 days, the
  music that plays and the manga in progress. Each appears only while it has something to show.
- **Keys.** An arrow key goes to the nearest tile in its direction and enters it at the item closest
  to the one left behind.
- **Loading.** A tile holds pictures only while it is within 360 px of the visible part of the page.
- **Dock.** `StyleNavigation` stands at the bottom centre: places, More, tools, profile. The tile of
  the open page is a little larger and carries its name; for a page inside More, the More tile takes
  that page's icon and name. Tiles are 52 px, 44 px in windows lower than 760 px, and shrink to 32 px
  before anything leaves the dock. They are solid, so the transparency of the navigation does not
  change them.
- **Room.** The dock reports its height, its margin and 12 px as `room.bottom`. Pages end above it.

### 6.6.2 Libraries and library pages

Seanime has no counterpart.

**Libraries**
- The dynamic banner, fed by recently added items.
- One section per server:
  - an h2 with the server's name and a health dot:

    | Dot | Meaning |
    |---|---|
    | green-400 | reachable |
    | orange-400 | relayed |
    | red-400 | unreachable |

  - its library tiles, in a grid of 2 to 4 columns.
- Local folders form one more section, "This device".

**A server library**
1. The custom-image banner, with the library's artwork.
2. A segmented control: Library | Collections | Playlists | Folders.
3. My lists' filter rows:
   - search, with a 500 ms debounce;
   - Genre, Sorting, Type, Watched state, Year and Resolution, as icon-labelled selects whose icon
     turns indigo-300 when the filter is active.
4. A virtualized poster grid; music libraries use square cards.

The sorts and filters come from the server's `Browse` capability.

**As built**

Libraries shows its tiles as shared 16:9 cards (`WideCard`) with the name and "24 titles · Living room"
below the picture. The style's `card-size` sets how many stand side by side, and `EpisodeMetrics.columns`
gives the arrow keys the same number. Rows of cards stand at least 20 px apart. "Match inbox" is at the
right end of the heading. Both pages start at the top of the page in a style that shows no artwork.
Where the picture fills the window (`BackdropForm.full`), both pages darken it behind the list.

The two lines under a library and under an episode take their sizes and their height from
`EpisodeMetrics`: 15 and 13 px in 48 px, or 14 and 12 px in 46 px where `Look.caption` is `tight`.

Server libraries and device shelves show the shared banner above the page. The backdrop rotates
through artwork from the grid's current window and Continue watching. Hovering or focusing a card
cross-fades to its artwork, and rotation resumes when the card is left. The banner zooms and dims as
the page scrolls.

Below the heading, the sort choices are at the left and the search field is at the right of the same
line. On a narrow page the field moves below. Continue watching follows when the selected library or
device shelf has in-progress media. It uses Home's episode cards and resumes from the saved position.
Server libraries scope the rail to their own items. Device shelves use the catalog's title kinds, so
an episode from an anime series appears under Anime and All titles. The poster grid fills the width
and only creates the rows near the window.

**Server titles** open the title page ([6.6.4](#664-title-page)). There is no server-specific
page.

### 6.6.3 Discover

**Layout**
1. The hero.
2. The segmented control.
3. The content: 16 px padding (32 px from 640 px) and 40 px between sections. It fades in over
   500 ms after a 600 ms delay.

**Tabs**

| Tab | Content |
|---|---|
| Anime | <ul><li>Trending now: genre chips over a poster rail.</li><li>Recently aired: episode cards.</li><li>Best this season</li><li>Best last season</li><li>You may have missed</li><li>Coming soon</li><li>Trending movies</li></ul> |
| Manga (3.1) | Trending manga, Trending manhwa, Trending manhua |
| Movies & TV (Akaru) | <ul><li>Shown when the profile has a Seerr account.</li><li>Rails: Trending, Popular movies, Popular shows, Upcoming movies, Upcoming shows.</li><li>Cards carry "Available", "Requested", "Waiting for approval" or "N/M seasons" badges.</li><li>Arrow keys move through the rails; Enter opens the request sheet.</li></ul> |

**As built.** The banner, the tabs with the source menu at the right, and then the shelves share one
left edge. Genre chips sit between the first heading and its cards. When a tab is chosen, the tabs
glide from where they were to where the new tab puts them, and the new content fades in as they
arrive. Seanime's Schedule tab has its own page here ([6.6.6](#666-schedule)). Plex details and the
request sheet share `TitleSummary`: the poster, one line of detail and the description.

### 6.6.4 Title page

One page for any title (anime, show or movie), whatever its sources (`app/(main)/entry/`).

**Order**
1. Header over the backdrop: cover, title, one metadata line, synopsis, actions, watched bar.
2. Season pills, with the source button at the right end of the row. Titles without season pills
   carry the source button at the right end of the tab row.
3. Tabs: Episodes, Related, Characters, Trailers, Details. Only tabs with content appear, and the
   row stays below the navigation while the page scrolls.
4. The chosen tab.

**Header**
- **Cover:** 216 × 314 px, or 164 × 238 px below 1200 px wide or 760 px high. Pictures always fill
  their frame.
- **Title:** 42 px, or 34 px compact.
- **Metadata line:** score, year and format, episode count or runtime, up to three genres.
- **Synopsis:** three lines. "More" opens the rest in place.
- **Readability:** a dark layer covers the backdrop up to the end of the text and then fades out
  over 440 px, so the text also reads on a white picture.
- **Actions:** the white play button names what it does (Resume S1 E4, Play, Watch again), then
  Download, save to My Lists, incognito and More. More holds the remaining title actions.

**Forms**

The page has three forms. A style names the one it wants in `Look.title-form`; `refined` is the
default and is what the sections above and below describe.

| Form | Header | Seasons | Episodes | Tabs |
|---|---|---|---|---|
| `refined` | The cover beside the text | Pills with posters | A grid in one or two columns | A row above the content |
| `cinema` | The artwork fills the window, no cover | One line with small posters | A row of large cards | Below the episodes, without an Episodes tab |
| `type` | The title in huge words, no cover | One line of words | A numbered list with large names; the row in progress or under the pointer shows its still | Large words above the seasons |

- **One file each:** `crates/akaru-ui/ui/title/<form>.slint`, mounted in `title/forms.slint`. A form
  inherits `TitleForm`, which owns scrolling, the backdrop, focus and the Related, Characters,
  Trailers and Details panels. The form places the header, seasons, tabs and episodes.
- **Framed picture** (`components/plate.slint`): with `BackdropForm.plate` the `type` form and the
  manga and novel title pages set `PagePlate` beside the text, 42 % of the window high, and center
  the text on it. The name may reach over the picture's edge, the story may not. A title without a
  wide picture shows its whole cover at the right end instead. `Plates` holds the measures.
- **Libraries and Discover** follow the `cinema` form in a style with a `full` backdrop: the heading
  drops its cover and sets the title large (`BackdropSpotlight`). The other forms keep the cover.
- **Shared model:** `ShownTitle` holds the derived texts and commands. `TitleForms` holds the chosen
  form and what it tells the controller: the order of its focus rows, its episode columns, whether
  the episodes run sideways and whether they stand apart from the tabs.
- **Tabs, seasons and corners** follow `Look` in every form. With `tabs` at `boxed` a thin outlined
  tile stands around each season and a rule under the tabs; `open` drops both. The chosen season
  and tab glow like everywhere else.
- **Episode tiles:** in `refined`, a style with the `tile` surface puts every episode in its own
  tile, spaced by `Look.grid-gap`.
- **Episode table:** in `refined`, `Look.episodes` set to `table` draws one line per episode
  (`title/table.slint`): number, name, air date, length, watched or progress, and download. It has no
  still, always one column, and rows of `Look.row-height`, at least 38 px. The other values of
  `Look.episodes` change nothing here, because the form already decides between columns, cards and
  numbered rows.
- **Page edge:** where a resting episode has no visible box, its picture or number starts on the page
  edge and the download icon ends on it; the box of the chosen or pointed-at episode reaches 12 px
  (14 px in `type`) past both edges. A visible box stands on the page edge itself.
- **Scrolled:** in `refined` the seasons and the source button fade out before they reach the
  navigation bar, because the tabs stay under it. In `type` a line below the tabs marks where the
  rows end. In `cinema` choosing a section scrolls until it can be read.
- **Titles that are too long** shrink to at most half size, wrap to two lines and then end in an
  ellipsis.
- **Related titles** are searched for when their panel comes into view.
- **One opening for every work.** The cover, name, facts, description with "More", buttons and
  progress of a title, a manga and a novel are the same component, `WorkHead` in `title/head.slint`,
  over the same `HeadBackdrop`. `HeadShapes` holds the measures of the three layouts, so a change
  there reaches all three pages. A page only fills in its own words and buttons. The description is
  set as one paragraph, and a missing fact, note or description leaves no gap.
- **Manga and novel pages** put their chapters under that opening. `ReadingHead` and
  `ReadingBackdrop` in `title/reading.slint` place it, and the whole description can be opened
  there, because these pages have no Details.

**Links and details rows**
- External links: AniList, TMDB, IMDb, and the server's web page.
- "Trailer". It opens Seanime's trailer modal (1024 px wide, 16:9, 12 px radius) with Akaru's own
  player and controls inside, never YouTube's embedded player (decision D17).
- The audience score.
- The studio, which opens a studio drawer.
- Genres, which link to Search.
- Rankings, from 768 px.

**More menu**, as each action applies: auto-downloader rule, Download season, watch order,
availability alert, metadata tools, Request and plugin actions.

**Opening season.** A title opens on the season that holds the episode to resume, otherwise on the
season with the next unwatched episode, otherwise on the first season. Specials count only when they
are being resumed. Returning to the page keeps the season it was left on.

**Episodes**
- One column, or two from 1200 px. Rows outside the window are not created.
- Each row has a 178 × 100 px still, number, length, air date when known, title and two lines of
  text. The episode to continue is lightly highlighted.
- Changing season cross-fades the list and scrolls back to the tab row when it was further down.

**Finding a source**
- The source button opens a blurred menu with the copies in the library. **Play from…** in a row
  opens the same choice for that episode.
- With streaming available the choice is a sheet with Library, Online, Torrent and Debrid, whose
  chosen tab glows. Quiet placeholders stand in for rows during a search.
- Panels keep their content until they have left the screen.
- **Play** uses the default policy ([part 2, section 2.6.1](2-core-subsystems.md#261-source-resolution)).

**Seasons and movies**
- **Seasons:** a title with several server seasons shows a scrollable season row above the
  episodes. Shows without per-season metadata keep the plain segmented switcher. The playing
  server's season item takes priority. With Plex connected, Plex's online metadata is the default
  for missing fields, including for shows from other sources. Akaru identifies the show by its
  Plex GUID or verified TMDB, TVDB, or IMDb IDs and matches seasons by number. TMDB
  `tv/{id}/season/{n}` and then matching split AniList entries fill remaining gaps. Offline mode
  uses cached metadata only. Each enriched season appears as a compact pill carrying its poster
  thumbnail (or number badge), season title, year and episode count. Selecting a season updates
  the header's poster, backdrop (falling back to the show's), season subtitle, year, episode
  count and overview. The transition respects reduced motion and spoiler settings can hide
  descriptions for unseen seasons. “All” entries keep the show's header, as do specials
  without their own art. AniList titles without multi-season
  server groupings remain one season each and link to the others through relations, as in Seanime.
- **Movies:** there are no season or episode parts. The page opens on Details, with the runtime,
  file and available sources.

**Other views**
- **Torrent and debrid:**
  - "Auto-select" switches above the same rail and grid;
  - choosing an episode either streams it or opens torrent search.
- **Online streaming:**
  - The inline player and the episode list sit side by side from 1536 px (the list 450 px wide),
    stacked below.
  - The list can switch to 40 px episode pills: the current one in brand-500, filler in orange.

**Lower sections**
- **Characters:** the first 10 main and supporting characters, in 1–5 columns, with 80 px images
  and 18 px / 600 names. Live-action titles show the cast from the server or TMDB instead, linking
  to person pages.
- **Extras** (Akaru): trailers and featurettes from servers, as an episode-card rail.
- **Relations and recommendations:** poster grids. Relation labels such as "Sequel (Movie)" sit on
  gray-950 at 90 %. Akaru adds "More like this" from the server's related hub.

**Person page** (Akaru)
- The title page header, with the person's photo.
- A short biography.
- A poster grid of their titles, those in the user's libraries first.

**Play from.** AniList titles include Library, Online, Torrent and Debrid in the episode drawer.
Library lists local and server copies and loads alternate server versions. Online lists the
servers and qualities for the selected provider and language. The title remembers the last
online choice. `Always use` makes the chosen source the title default. A provider and language
can have a custom series ID and episode offset. Torrent and Debrid offer automatic selection
when available and open Torrent search for manual selection. An empty provider list links
to the Marketplace with that kind already chosen, and an unconfigured Debrid tab links to
Settings → Media sources.

### 6.6.5 Torrent search

Torrent search opens as a bottom sheet from the Torrent or Debrid tab. Search can target a title
or episode across all enabled torrent providers or a selected provider. Release group, resolution
and episode or batch filters apply to the results. Typing is debounced by 500 ms. Rows show the
release, provider, batch or episode, size, date, seeders and quality when supplied. Viewers can
play a release, pick a file from a batch, send the torrent to their download client or download
it through debrid.

### 6.6.6 Schedule

Schedule opens on All anime. Each profile remembers the selected tab, release filter, first
day of the week, watched marks and episode pictures. Existing calendar preferences keep their
choices and start on All anime.

- **All anime** reuses Discover’s public AniList schedule and fetches missing weeks through the
  same request gate. The cache lasts six hours. Adult titles are excluded. Followed titles carry
  a mark. The next card prefers followed shows airing within 24 hours.
- **Following** includes AniList shows on the current and planning lists and matched local
  anime. A profile without either can connect AniList here.
- **Popular** loads Cinemeta on demand. A movie shows its date without a made-up time. Several
  episodes released together share one line. Choose a release to open its library title or search
  for it by name.

The next release and a month of numbered days sit beside the scrolling agenda when the window
has room. Dots mark days with releases. A ring marks today. Choose a day to reveal it in the
agenda or among the pictures under Already aired this month. The arrows move by month, or by
week in the single-column layout below 920 px. Today returns to the current date.

Each busy day shows the eight most popular releases in time order, plus any other followed
shows. Show all expands the day in place. A day that would hide fewer than four releases shows
them all. Previously aired releases put unwatched titles first.
The countdown updates once a minute while the page is open.

A right-click on any release opens the same menu as a poster: open it, play it, save it to My
lists or hide it. A hidden release keeps its place and time, without its name and picture.

### 6.6.7 My lists

**Tabs.** A segmented control: Anime | Manga | Stats, plus Movies & TV when Trakt or Simkl is
linked.

**Filters**
- A row with the list, a search field (500 ms debounce) and reset.
- A grid of icon-labelled filters, 2 or 7 columns wide: Genre, Tags, Sorting, Format, Status,
  Season and Year. Sorting has 16 options and defaults to highest score.

**Sections.** Watching, Rewatching, Planning, Paused, Completed, Dropped, then custom lists, each
with a count. Manga says Reading and Rereading. The status of a title has no colour of its own.

**List editor**
- A popover from 1024 px, a modal below.
- Edits status, score, progress, dates and rewatches.
- Saves to AniList or to whichever tracker owns the list.

**As built in Slint.** One toolbar holds the Anime and Manga tabs, the list, title search, sorting,
Filters and reset. The other filters open in a blurred pop-out, and a badge counts the active ones.
Entries are grouped by status and custom list in a windowed poster grid. When entries are added or
removed, the visible cards glide to their new places. A cover shows how far a title is as a 4 px line
along its lower edge. The source switch opens the profile's local
list or cached AniList list when an account scope is available. The editor is a blurred pop-out that
saves status, score, progress, dates and repeat count to the selected scope and supports removing
entries. Account changes appear immediately and sync through the queue.

**Stats** is its own page: an overview, the watch history, then one section for each source. Numbers
count up and charts grow once, when the data first arrives, and never again on refresh. Charts use
one accent and its shades.

### 6.6.8 Search

Search is one page with three shapes and one search behind them (`SearchMode`):

- **Idle**, with nothing typed and nothing filtered: a question, the field, the reach chips, saved
  searches, recent searches and genre tiles. The tiles show pictures the app already has, from the
  library and from Discover. They never cause a download. A genre without a picture is a flat tile.
- **Stage**, for a title typed under Everything: the best match as a wide card with its real action,
  up to four more titles from the person's own library beside it, then one row for each kind.
- **Grid**, for one kind or any filter: the usual cards, more of them on scroll.

The field glides from the middle to its place under the bar (`Tokens.motion-field`, 300 ms).

Search and Spotlight follow the [style](#6611-styles) through the shared parts and through
`SearchLook` in `ui/search/parts.slint`, which derives the size of the question and of the best match
from `Look`. The advanced search keeps its big type in every style.

**Best match.** `StageHit::order` decides: the exact title, then the person's own library, then how
well the title fits, then popularity. `search/stage_tests.rs` holds the examples.

**Nothing jumps.** Each source is a `SearchSlot` with its own answer. `Stage::compose` shows groups
in a fixed order and holds a group back until every source above it has answered. Titles that are
shown keep their place. In the grid, later answers and later pages are added at the end. A new query
drops the answers of the old one. The old results stay, dimmed, until the first new answer.

**Asking.** Changes are collected for 250 ms. AniList gets one request at a time. Answers are reused
for five minutes. An offline app asks only its library and the installed extensions. Sources that
fail are named in one small line.

**Recent and saved searches** are stored for each profile (`SearchMemory`, table
`search_memory_v1`): ten recent, twenty saved. A search is remembered when it is submitted or a
result is opened, not while it is typed, and not while the profile hides its activity. Neither is
written to a log.

**Advanced search** is the same page with `SearchData.advanced`. It fills the window: big type for
the query, a sentence that says what is searched, all filters in a column (a sheet under 1100 px)
and the grid. Every word that can change jumps to its filter, and its cross removes the condition.
Open it with the Advanced button, Ctrl+E (⌘E), Spotlight or `/advanced`. Escape goes back and keeps
everything.

#### How to add a search filter

A filter is one entry in `FILTERS` (`crates/akaru-app/src/search/filters.rs`). Page, sheet, chips,
sentence, keys and requests all read that table.

1. Add the value to `SearchConditions` in `search/conditions.rs`. Its default means "any". Saved
   searches store this struct, so raise `SearchMemory::VERSION` and migrate.
2. Add an id to `FilterId` and an entry to `FILTERS`: heading, the kinds it fits (`areas`), when it
   is shown, and its control, either options or a span with two ends.
3. Fill in how it is answered. `ask` puts it into the AniList request (`Remote::Asks`) or states
   that it is only checked on the found titles (`Remote::Checks`). `accepts` checks a title the app
   already has. Without `accepts`, sources other than AniList are left out while the filter is on,
   and the page says so.
4. Fill in `say`, the words for the sentence, and `drop`, which removes one of them. Put the id into
   `SAID` where it reads best.

`every_condition_can_be_said_and_taken_away_again` fails when a filter has no words or cannot be
removed.

### 6.6.9 Live TV

Seanime has no counterpart. The page is built from the Schedule and Auto downloader parts.

**Layout**
- The dynamic banner, fed by what is on now.
- A segmented control: Guide | Channels | Recordings | Rules.

**Guide**
1. A "What's on" rail of episode cards with elapsed bars.
2. The guide itself:
   - a 200 px channel column (logo, number, favourite star) and a time header, both sticky;
   - 30-minute columns, 240 px wide, of guide cells ([6.5.17](#6517-components-akaru-adds));
   - a 2 px `brand` line at the current time;
   - a day selector, as chip tabs.

   The guide is virtualized on both axes ([part 2, section 2.11](2-core-subsystems.md#211-music-live-tv-seerr-discord-manga)).

**Other tabs**

| Tab | Content |
|---|---|
| Channels | A grid of channel tiles, favourites first. |
| Recordings | Episode-card grids by show, with a badge for each recording's state. |
| Rules | Recording rules, using Auto downloader's rule rows and rule editor (fieldsets with uppercase legends). |

**Playback.** Playing a channel opens the player with the live seek bar ([6.7](#67-player-chrome)).

**As built (Slint).** The heading row names what is on now on the first favourite, or the first
channel, with Watch live and Refresh. Guide, Channels, Recordings and Rules are tabs with the soft
light. The Guide tab shows On now, up to twelve cards (favourites first, with elapsed bars, hidden
when the page has less than 680 px below the bar), a Now button and seven days, then the grid: a
channel column up to 210 px wide (number or logo, name, favourite star), a 40 px time header, 60 px
rows, 240 px per half hour and a now line. The grid repaints on scroll and every 30 seconds while
the guide is showing; Channels repaints only when a programme ends; Recordings and Rules have no
timer. Choosing a programme opens a sheet with its times and summary, Watch live while it airs, and
Record programme and Record series with the server's options as switches, number fields and pickers.
Channels is a list rather than a tile grid: now and next per channel, favourites first. Recordings
groups Upcoming, Recorded and Failed by show, with Play for finished recordings and Cancel, Delete
or Remove. Rules lists each rule as Series or Programme, with Edit for the server's options and
Delete behind a confirmation. Spotlight's Go to group lists Live TV. Review screenshots are 80 to 87.

**Keyboard and controller.** Focus in the grid belongs to a programme, not to a cell on screen
(`pages/live_tv/focus_map.rs`). Its key is the start time, so it survives scrolling and repaints,
and the graph holds only the rows and programmes around it. Left and Right walk one channel, with
the star and the channel name at the left end. Up and Down stay at the same time of day. The grid
glides to keep the focused programme in view. An open sheet has its own graph, and closing it
returns to the programme. In a sheet, Left and Right change a picker and Enter starts typing in a
number field.

### 6.6.10 Music

**Music library.** The Music rail entry opens recently played songs and recently added albums,
with square artwork cards. Artists, Albums and Playlists use the same square grid. The Songs
tab uses track rows with duration and queue actions.

**Album, artist and playlist pages.** The header pairs the title with a square cover. Album
and playlist pages show tracks in server order. Artist pages show the discography and top
tracks. The Instant mix button starts a server-generated mix from the current artist, album or
playlist. Shuffle starts the selected collection in a randomized order. Play next inserts
tracks after the current song, and Add to queue puts them at the end.

**Mini-player.** A 400 × 88 px card stays docked across navigation. Its 64 px cover sits next
to the title, artist and transport buttons, with a 3 px progress line along the bottom. Drag the
card along the bottom edge, click the cover or title, or press Ctrl+M to expand it. Progress moves
once a second, together with the elapsed time.

**Now Playing.** The full-height sheet uses the blurred album cover as its backdrop and shows
the cover up to 360 px square, seek and volume sliders, and shuffle and repeat controls.
Timed lyrics scroll with the track and highlight the current line in white. The 448 px queue
sheet shows playback order and lets the user jump to another song. The sheet grows out of the
mini-player, and the cover cross-fades when the track changes. The current track has the soft
light in track lists and in the queue.

### 6.6.11 Downloads

Dedicated downloads and offline management page (`Route::Downloads`, `ui/downloads.slint`, `src/pages/downloads.rs`) backed by `akaru-downloads` ([part 2, section 2.9](2-core-subsystems.md#29-downloads-and-offline)).

**Header**
- Summary line (`N in the queue · M saved · X used`). It leaves out what there is none of, and an
  empty page has no summary line.
- The offline mode switch, the shared `ToggleSwitch` with its name beside it, toggling `App::set_offline_mode`.
- `"Sync now"`, triggering push-before-pull progress replay and sync rule evaluation with toast feedback.
- A settings sheet, the shared `Modal`, for custom download folder, global concurrency, and per-host concurrency.

**Tabs.** A segmented control: Queue | Saved | Rules | Trip mode | Connections.

| Tab | Content |
|---|---|
| Queue | Download rows showing title, source/quality, its status in words (`Downloading`, `Waiting for <Server>`, `Queued`, `Paused`, `Failed`, `DiskFull`), progress bar, byte or file counters, speed, and pause/resume/cancel buttons, plus a calm empty card when idle. |
| Saved | Grouped offline title cards with cover art, item count, disk usage, open-title navigation, and profile unlink/remove actions, plus an empty card when no offline items exist. |
| Rules | One row per sync rule showing title, `"Keep N unwatched"` or `"All episodes"` semantics (including specials badge), active/paused status pill, and edit modal (`episode_count`, filter mode, `include_specials`, `enabled`, save/delete). |

**Per-item downloads**

Episode and movie cards, manga and novel chapters, remote books, and torrent and debrid
results share a 32 px square download button. Its centre stays fixed beside the Read button.
A dim track around the arrow means queued or waiting. An accent arc fills clockwise as bytes
or chapter pages arrive. Reduced motion applies each update immediately. The tooltip shows
the percentage during transfer.

Selecting a queued or running download opens Downloads → Queue, where the user can cancel it.
A paused download shows a resume button. A red retry button retries a failed request or resumes
the failed job. A green check indicates a saved copy. Removing the copy restores the download
button. The controls follow the current profile’s downloads, including jobs started from a
season or another page. Each chapter uses its own provider key. A batch file follows its
release and file index. An external torrent client reports handoff only.

The title page also offers Download and Download season. Play from… prioritizes This device
and plays the local file directly, recording progress offline. Readers and extensions send
chapters and books to the same Queue and Saved tabs.

### 6.6.12 Match inbox

Seanime's unmatched-files drawer and its scan summaries, combined into one page ([6.9](#69-akarus-own-concepts-inside-the-seanime-frame)).

**Tabs.** A segmented control: To review (N) | Scan summaries | Ignored | Hidden.

**To review.** One group per folder, containing:
- the folder chip;
- the file checklist;
- suggestion cards:
  - 112 px covers; the selected card has a `brand` border;
  - the reason for each guess, such as "title 0.94, year 2024, 12 of 12 episodes";
- "Match selection";
- an AniList or TMDB number field;
- "Ignore selection".

Keys:

| Key | Action |
|---|---|
| Enter | Accept the top suggestion |
| F | Focus the search field |
| I | Ignore |
| J / K | Next / previous group |

**Scan summaries**
- A date select and a file search.
- One card per scan, with its log: info in blue-300, warnings in orange-300, errors in red-300.

**From Seanime, unchanged**
- **Scanner modal** (672 px): skip locked files, skip ignored files, the matching source, and a
  full-width "Scan" button.
- **Library Explorer**, a bottom sheet:
  - a virtualized file tree, with 40 px rows and 20 px indents;
  - unmatched files in orange-300;
  - a 320 px info panel.

**As built.** Match inbox groups files by folder in To review, Ignored, and Hidden and shows
the facade's scan history in Scan summaries. The review page supports choosing a scored
suggestion, fixing a match by AniList or TMDB number, ignoring or hiding a selection, and locking
a corrected match. Ignored files can be reopened and hidden files can be restored. Library
folders exposes root management and scanning for the active profile. Scan-progress and
watcher updates refresh the page.

The folder manager and the preview of a change are `Modal`s in `InboxSheets`, mounted by the
window, so they cover the navigation too. Check times follow the local clock.

### 6.6.13 Torrents, debrid and auto-downloader

**Settings → Media sources** answers where things come from. Debrid accounts stand first, unfolded.
Below them each kind of source (torrent trackers, online streaming, manga, novels, catalogs) says
what is installed and how much the Marketplace offers, and **Browse** opens the Marketplace with
that kind chosen (`Page::Marketplace(ExtensionShelf)`). A kind the Marketplace does not have stays
away until one is installed. The preferred tracker and streaming site appear once there are two to
choose from.

**Settings → Streaming and downloads** holds the preferred resolution, sub or dub, torrent
auto-selection, the torrent download client, downloads and the auto downloader.
Built-in torrent and debrid jobs appear in Downloads. External torrent clients display the
transfers they own.

The transfer status and auto-downloader designs follow Seanime:

| Page | Anatomy | Refresh in Seanime |
|---|---|---|
| Torrent list | rows tinted by state, 4 px progress bars | every 1.5 s |
| Built-in client | a 192 px filter column, a toolbar, and a wide table with an inspector | — |
| Debrid | the same rows | every 30 s, or 5 s while active |
| Auto Downloader | Tabs for Rules, Profiles, Queue and Settings. Rule rows carry a round cover and an RSS icon when it has no cover. The rule editor uses titled groups and can test a rule. | — |

**Rules** opens an editor for a new or existing AniList rule. The title, episode, release filter
and source groups include provider and scoring profile selection. Two groups stand side by side
with equal columns, and sizes are written in MB. A rule that is switched off says
Paused. **Test this rule** shows matching releases and scores from the current inputs.

**Profiles** edits score, required and blocking conditions, the minimum score and the delay.
**Queue** shows staged, active, finished and failed transfers. A failed transfer can be retried,
and each row opens its title. **Check now** polls enabled rules on demand.

**Settings → Auto downloader** controls automatic polling and target selection. The page's
**Settings** tab also manages RSS feeds, the library folder, and the optional path mapping for
external clients. The download app is set up under Streaming and downloads, debrid under Media
sources.

### 6.6.14 Extensions and plugins

**Extensions**
- The rail opens **Installed** and shows the active profile's available-update count. The
  segmented control switches between **Installed** and **Browse**. Both tabs have search and
  kind filters.
- **Installed** groups extensions that need permission review, invalid extensions and disabled
  extensions, followed by enabled extensions grouped by kind.
- Cards use a grid of two to four columns with 48 px icons, trust and state badges.
  Badges are neutral; only a state that stops the extension is red. A card
  opens its details in the shared dialog.
  Installed cards also offer **Preferences**. **Docs** and **Code** appear when the entry supplies
  the corresponding links.
- The dialog shows details, permissions, per-profile preferences and supported provider
  features. It offers install, update, enable, disable and uninstall as applicable. Install,
  update and enable ask for consent, with sensitive permissions in red. **Update all** reviews available updates in sequence.
- **Add repository** accepts a marketplace index or manifest URL, takes a public key for signed
  indexes, and lists removable repositories. **Browse** includes the bundled catalog and
  the profile's added sources. [Marketplace formats and trust](3-extensions-and-marketplace.md#37-marketplace-client)

**Plugins** appear in:
- the tray ([6.5.1](#651-navigation-bar));
- plugin pages in the rail;
- context-menu items;
- plugin commands in Spotlight.

Plugin UI is the declarative tree, drawn with these components ([part 3, section 3.5.2](3-extensions-and-marketplace.md#352-native-ui-from-a-declarative-tree)).
Seanime's webview slots are not available, because Akaru has no web view.

### 6.6.15 Settings

**Layout**
- A sidebar on the left, 292 px wide and 220 px in narrow windows, with a search field and ten
  places in three groups: **Akaru** (Look and feel, Home), **Media** (Library and servers,
  Media sources, Playback, Reading, Streaming and downloads) and **You** (Accounts and sharing, Shortcuts and
  backup, About). The name and the sign of the current place glow; nothing stands behind them.
- Content up to 1148 px wide. The groups, their headings, rows, corners and distances follow the
  chosen style through the shared parts: cards in Floating, Poster, Mosaic and Today, open groups
  without a box in the others. A row has a name, one short sentence when it helps
  and its control on the right: a segmented picker for up to four choices, a switch, a slider with
  its value, or a dropdown for long lists. Controls are 36 px high, 32 px in dense
  styles, and drop below the name when they do not fit. The scrollbar sits in the page margin, outside the cards.
- Rarely used rows fold out under **More options** in their card. Closing keeps the rows until the
  fold ends. Reduced motion opens and closes at once.
- Search matches the start of words in names, sentences, choices, card titles and a list of
  everyday words (`pages/settings/search.rs`), and a plural also finds the singular. Names of
  whole places count only when typed in full or when nothing else matches. Each result names its
  section and opens the row, unfolding its options and lighting it up briefly. A setting that
  waits for a switch can be found while the switch is off; it then opens on that switch.
- A list of more than four choices is one stop for the keyboard and controller, and Enter opens
  it. Sliders with more than forty steps move five steps per press. The hex field, **Apply** and
  the colour picker are separate stops. Moving up or down onto a segmented picker or the drawings
  of the styles starts at the saved choice.
- A message from Settings stays at the top of the page, and shows as a small panel at the bottom
  for six seconds when the page is scrolled down.
- Older settings links open the right place and scroll to their row.
- Account, torrent client and license windows cover the whole window.
- Every change applies live and is saved straight away: to the profile for appearance, interface,
  player and shortcut settings, and app-wide for downloads.

**Sections shipped**
- **Home**: the featured backdrop, one list that reorders and hides the Home sections (drag a
  handle, use the arrow buttons, or hold Ctrl with Up or Down), and pinned libraries.
- **Accounts and sharing**: profiles and trackers, Akaru Link (its options show once it is on), and
  showing what's playing on Discord (off by default, stored per profile in
  its own `presence_preferences` record). Sharing applies to every running Discord client.
  While Discord is on, *Show cover art* uses a public cover for playback and reading when
  available. Turning it off leaves the Akaru icon in place. The setting defaults to on for new
  and existing profiles. *Show what I'm reading* controls manga, novels, books and narration
  and defaults to on. The hat and glasses button in the
  action row on show, movie, manga and novel pages and beside each book toggles privacy for
  that title in the current profile. It is reachable by keyboard or remote. The button reads
  *Hide from Discord* when shared and changes to a filled button labeled *Hidden from Discord*
  when private. Hiding a title clears its activity immediately. Unhiding it allows the next
  update to share it again. The private list survives switching Discord off and back on.
- **Look and feel** ([6.6.15.1](#66151-look-and-feel)).
- **Profiles & accounts** and **Media servers**: the accounts and sign-in pages, embedded.
- **Library**: the folders Akaru scans (add and remove) and a link to the match inbox.
- **Player**: the look of the controls, the pause screen, automatic intro, recap and credit skipping, autoplay of the next episode, and forced
  OpenGL output.
- **Downloads**: the download folder, simultaneous and per-server downloads, and the free space to
  keep, in GB and MB.
- **Streaming**: providers by name, with the id added only when two share a name. With none installed
  the row offers to install one.
- **Auto Downloader**: where new episodes go, with a hint when that app or account is not set up.
- **Keyboard shortcuts**: every global and player shortcut, rebound by selecting it and pressing
  the new chord; Escape cancels. A chord already in use anywhere is refused with the name of its
  owner, because global shortcuts are resolved before player ones. A key whose action is not built
  yet says so. Overrides are stored per
  profile and read by the key router and the player.
- **Export and import**: a versioned JSON document (`akaru-profile-settings`, format 1) of the
  profile's settings, theme and shortcuts. Imports are validated before they are saved.
- **Requests**: connect Overseerr or Jellyseerr (the address, **Check**, then the sign-in the
  server allows), see the account with what it may request, and disconnect. Below it, **My
  requests** lists the profile's requests with their status; a pending one can be cancelled and
  any can be opened in the request sheet. My requests lives here rather than as a Discover row
  because it belongs with the account it is made with, and its Cancel action would crowd a
  poster rail.

**Request sheet** (a modal over any page): the poster, year, genres, overview and availability;
for shows, a checklist of seasons with those already available or requested disabled and **Select
all**; a 4K switch when the account may request in 4K; and server, quality and folder pickers when
it may make advanced requests, preset to the server's defaults (its anime defaults for anime).
The submit button counts the chosen seasons. After a request the sheet shows whether it was
approved or waits for approval, and the Discover rails and My requests refresh.
- **About**: the version and the third-party licenses from `assets/licenses/`.

**As built in Slint.** Profiles & accounts shows the AniList account state and opens browser
sign-in with a loopback callback or a pasted-token form. It offers sign-out, upload of local
anime and manga lists, and the automatic rewatch setting. The page links to My Lists and
Media servers. MyAnimeList, Trakt, Simkl and MDBList appear only while one of them is connected,
since the interface has no sign-in for them. `LoginError::advice` and `tracking_advice` turn each
failure into a plain sentence. The token form is a `Modal`, `TokenSheet`.

#### 6.6.15.1 Look and feel

- **Style** comes first and is the largest part of the page: every style of
  [6.6.1.1](#6611-styles) as a drawing with its name and one line. It changes the whole app and
  leaves the shelves and settings as they are. The arrow keys walk the drawings as a grid, and only
  Left from the first column goes to the list of places.
- Card sizes, titles under covers, the picture behind pages and the position of the bar stay the
  person's own choice on top of the style.
- **Navigation bar position**: Match the style (the default), top, left, right or bottom. Left and
  right are the icon rail; top and bottom are a horizontal bar with the same items, badges, profile
  avatar and settings. Match the style uses the navigation of the chosen style. The `ShellLayout`
  global exposes the inset of each edge, and pages, toasts, the profile menu and the docked music
  player lay out inside those insets. The player hides the bar.
- **Names in the bar**: Icons only, Automatic (names when there is room, or when pointing at a side
  bar) or Always, which keeps a side bar open. **Bar transparency**: 0% is solid. **Bar style**
  changes a bar on the left or right.
- **Theme** means colours: Akaru Dark (the default), the presets of [6.11.4](#6114-presets) including the light
  Paper, installed palette extensions, and Custom when a background colour is entered.
- **Accent colour**: seven swatches, a six-digit hex value, or the theme's own accent.
- **Previews**: each position and theme is a miniature of the app in its own colours, drawn with
  the current bar position: the bar, the accent, surfaces and cards. The selected option has the soft
  light and a check mark.

**Seanime tabs that change**

| Seanime tab | In Akaru |
|---|---|
| Desktop Media Player, External Player Link | Fold into External players. |
| Transcoding / Direct Play | No counterpart: servers transcode, and local files play directly. |
| Denshi | Its options fold into App. |

#### 6.6.15.2 How to add a setting

A setting is one entry in a table. The page, the search, the keyboard walk and saving come from it.

1. Add the field with its default to the part of `ProfileSettings` it belongs to in `akaru-app`.
   A field added after a release needs a new version of the record and a step that reads the old one.
2. Add the entry to the table of its place in `akaru-slint/src/pages/settings/`: `look.rs`,
   `playback.rs`, `reading.rs`, `streaming.rs`, `downloads.rs`, `sharing.rs` or `autodl.rs`.

   ```rust
   Video::switch(
       "player.pause-screen",
       "Pause screen",
       |settings| settings.player.pause_screen,
       |settings, on| settings.player.pause_screen = on,
   )
   .detail("Show the story and the next episode when you pause.")
   .words("pause story next episode information"),
   ```

   `switch` is on or off, `choice` picks from names and `amount` is a slider. `section` starts a
   new card, `belongs_to` puts a row under another switch and `words` are what people may type in
   the search.
3. Add the id to the list in `inventory.rs`. Its test fails while an id is missing, used twice or
   gone without being named as removed.

To remove a setting, delete the entry and name its id as removed in `inventory.rs`. A setting only
earns its place when it changes something people can see or hear, and when the app cannot decide it
well by itself.

### 6.6.16 Akaru Link, profiles and first run

**Akaru Link** opens a 768 px modal inside the navigation insets. Its Devices tab shows
each key's short fingerprint, connection status, shared library and Companion Remote
permission. A connected device that granted remote permission also exposes Play and Pause.

**Pair a device** displays an eight-digit code, a button to copy the invite address, and
a QR code for phones to scan. **Join an invite** accepts an invite address and code.
Both devices then confirm the other device's name and key fingerprint.

**Shared libraries** lists the files in the local share or a selected peer's share. The
local share also offers **Watch together**. **Watch parties** shows incoming invitations
and lets the host invite paired devices. The watch party chat floats at the bottom left,
16 px inside the navigation insets, up to 400 × 500 px. On the player it sits above
the seek bar. Its Party button opens the invitation controls from playback.

**Settings → Akaru Link** controls whether Link appears in the navigation, which local
folder it shares, and whether approved devices can use Companion Remote.

**Profile picker** (`Page::Profiles`, no Seanime counterpart)
- **When it shows.** At startup when more than one profile exists or none is active, and after a
  profile is deleted.
- **Layout.**
  - The plain background of the theme, with the window buttons at the top right.
  - The logo, then "Who's watching?".
  - Round avatars of 132 px, or 104 px when the row would not fit, with a picture or an initial on
    one flat, slightly muted colour. A locked profile carries a lock badge. Rows wrap, the last row
    is centred and long lists scroll.
  - An "Add profile" tile, and "Back to akaru" when the picker was opened from inside the app.
- **Keys.** Arrows walk the grid, Enter picks, Escape goes back.
- **PIN entry.** Choosing a locked profile opens `PinSheet`, which takes the keyboard and opens the
  profile at the fourth digit.

**The style on these pages.** The first start, sign-in, the picker, Link, the match inbox and the
metadata sheets hold no corner, box or heading size of their own. `Pane` and `PressPane` are the
box and the pressable box: an edge in glass styles, a plain tile, a line, or nothing, as `Look`
says, and `Pane.inset` is the room beside the content, which is 0 without a box. `StepCard` drops
its panel in styles without boxes, `StepTitle` follows the page heading within 24 to 44 px, and
`MenuRow`, `TextArea` and `CodeBox` do the same for menus, long text and pairing codes. Avatars
stay round in every style.

**Profile menu.** The rail's bottom avatar opens a frosted menu anchored to it. It holds:
- the current profile;
- Edit profile;
- the other profiles, to switch;
- Add profile;
- Switch profile, which opens the picker.

**Profile editor.** A modal with:
- **Picture.** "Choose picture" opens the desktop portal's file chooser; Akaru crops the image
  to a centered square. Remove is also offered.
- **Name.** Done saves it.
- **PIN lock.** Set, change or remove a four-digit PIN.
- **Delete profile.** An inline confirmation with a red button, which explains what is removed.

**First run** (`Page::Onboarding`). The shared `StepCard`, which sign-in uses too: a centred card
on the plain background that moves between steps, grows with its content and scrolls inside when the
window is low. New profiles go through it, and the welcome step is skipped when other profiles already exist.
1. **Welcome**, with what Akaru brings together.
2. **Make it yours**: the name and picture.
3. **Pick a style**: the style picker of Settings and Home, with Floating chosen beforehand.
4. **Connect AniList**: the loopback sign-in, with a waiting row while the browser is open.
5. **Add your media**: connect a media server (through the sign-in page, then back to this
   step) or add a folder on this device (Browse… or a typed path).
6. **You're all set**, which marks the profile as set up and opens Home.

Every step after the welcome can be skipped. **No media server is required.** Without any server
or folder, Home shows an "Add something to watch" card with the same three choices instead of
empty rails.

### 6.6.17 Offline layout

**When it applies**
- No server or tracker can be reached, or offline mode is on.
- Seanime enters this layout only when the user turns offline mode on; Akaru also enters it on its
  own.

**The layout** is Seanime's offline layout:
- The rail holds:
  - Home, with downloaded titles;
  - Libraries, with "This device";
  - Manga;
  - Downloads;
  - Settings.
- The profile avatar reads "Offline".
- Other routes redirect to Home.
- Title pages show only the header and the downloaded episodes.

**Coming back online.** When the network returns, a toast offers to switch back.

## 6.7 Player chrome

Seanime's player (`features/video-core/`) is the model on every platform. mpv draws the video
underneath ([part 2, section 2.12](2-core-subsystems.md#212-mpv-integration)).

### 6.7.1 Containers

**Full player**
- Playback opens as a full-height layer that slides up over the page in 500 ms. The rail hides.
- **Esc**, step by step:
  1. leaves full screen;
  2. shrinks the player to the mini-player;
  3. asks whether to stop.

**Mini-player**
- 400 px wide (300 px below 1024 px), 16:9, 8 px radius, extra-large shadow.
- Sits 20 px from the bottom-right corner.
- It can be dragged, and snaps to the nearest corner when released.
- Dragging it more than halfway past the right edge parks it, with a brand-300 ring.
- Switching between full and mini animates over 320 ms, `cubic-bezier(0.22, 1, 0.36, 1)`.

**Platforms**
- On macOS, full screen is a native space.
- On phones and TV, playback is always full screen.

### 6.7.2 Controls

The controls are drawn from one set of parts (`ui/player/parts.slint`, `buttons.slint`,
`volume.slint`) and placed by a small layout file for each look. A new look is one layout file and
one line in `ui/player/styles.slint`.

**Looks**, chosen in Settings, Player. "Match the style" is the default and takes the look that
belongs to the chosen style. A change applies to the next film that opens.

| Look | Layout |
|---|---|
| Islands | A title pill at the top. Three glass pills at the bottom: moving around, the seek line with the time, and tools. |
| Floating | One centred glass panel, about five eighths of the window and at most 1400 px wide. The seek line is above the buttons and play is the large button in the middle. |
| Big type | No glass. The episode title is set large above a full-width seek line, and bare buttons sit under it, on a soft dark fall-off. |

Every look has the same buttons: back, play, 10 s back and forward, previous and next, volume,
subtitles and audio, episodes, settings, picture in picture and full screen. Previous shows only
when there is something to go back to, and Big type has it only for live TV. Below 900 px the jumps and picture in picture leave the row,
and picture in picture moves into the settings menu. Live TV without a buffer has no seek line and
no jumps.

- Buttons are at least 40 px and usually 46 px, with 22 px icons.
- Controls appear when the pointer moves 15 px and hide, together with the cursor, after a moment
  without movement. They stay while the pointer is on them, while a menu or the episode list is
  open, and while the keyboard or controller is moving through them.
- They rise 6 px as they fade in and leave faster than they came. Once hidden they are not drawn,
  so a playing film causes no interface redraw, and controls at rest cause none either.
- With reduced motion every state changes at once.

**Seek line**
- One segment for each chapter, 4 px apart and 5 px tall. It thickens by 3 px under the pointer,
  and the chapter being pointed at by another 3 px. A thin white line marks an intro, recap or
  credits under its segment.
- Played is white, the rest is white at 24 %, buffered and pointed parts are a little lighter.
- It takes pointer input over 40 px. Pressing and dragging scrubs, and the seek happens on release.
- Hovering or scrubbing shows a preview above the pointer, kept inside the window: the nearest
  storyboard frame ([2.12.6](2-core-subsystems.md#2126-thumbnailer)) in its own shape, then the
  chapter title and the time. Until a frame exists only the time shows.
- When the file has no chapters, server markers (intro, credits, recap) become chapters.

**Volume**
- The button opens a slider when the pointer or focus reaches it: an upright capsule above the
  button in Islands, a strip beside the button in the other looks. It closes shortly after the
  pointer leaves. The capsule shares its place with the panels, so it leaves as soon as a menu or
  the episode list opens and stays away until that closes. The wheel and the keys still work.
- It runs to 150 %, with a small mark at 100. Dragging holds lightly at 100. When the sound is
  passed through to a receiver it ends at 100.
- The fill is flat white. The part above 100 is a flat warning red (`loud` to `loudest` in the
  overlay tokens) with a clean edge at the mark. Muted turns it grey.
- Keys and the mouse wheel show the same slider with its number at the top of the picture.

**Menus**
- Audio and subtitles share one panel with two columns, and subtitle size, subtitle delay and audio
  delay below. Choosing a track keeps it open. Settings, picture, shaders and chapters use a list
  of the same glass, 320 px wide.
- What somebody picks is kept for that title: a show keeps it for all its episodes. The settings
  menu then has a row **Audio and subtitles**, "Back to defaults".
- Menus fade, rise 10 px and grow from 96 %, and close faster. A click beside a menu closes it.

**Pause screen**
- After about 1.5 s of pause the film darkens and the title, story, time left, the time it ends
  and the next episode appear. Any input brings the normal controls back. It can be turned off in
  Settings, Player. Spoiler protection covers the story, titles and pictures here as well.

**Episodes**
- The episode list slides in from the right with the season's episodes, their progress and a season
  menu. From 1100 px the film shrinks to a rounded frame beside it. In smaller windows, and where
  the film cannot be moved, the list lies over the picture.

**Up next and skipping**
- "Skip intro", "Skip recap" and "Skip credits" slide in at the bottom right above the controls.
- The next episode shows as a card in the same place: picture, title, a 10 s countdown, "Play now"
  or "Choose source", and "Cancel". The next episode has already been resolved at 80 %
  ([6.9](#69-akarus-own-concepts-inside-the-seanime-frame)).

**Hints**
- Play and pause flash in the middle, a jump shows its seconds on the side it went to, and short
  messages appear at the top.

**Picture in picture** keeps close, restore, play, skip, Up next and the seek line with its times.
Drag the picture to move it. Resize from any edge or corner. P, Escape and Restore bring the
video back. Close returns to the previous page, or Home for a file opened directly. The small
window uses the same player and video surface, with no glass or hints from the full controls.
On macOS the system player takes precedence.

On other desktops the window leaves full screen and maximized mode before Akaru saves its
normal bounds and requests a quarter of the screen width, usually 320 to 640 logical pixels.
The small controls wait for the real size. On exit the normal size comes back before maximized
or full-screen mode. Window events drive the change, with a two-second limit on a missing
reply. The compact size is never a preference.

- On KDE Plasma Wayland, a temporary KWin script places the window near the lower right of the
  work area, sets Keep Above and hides its taskbar entry. It matches the normal Akaru window
  by process ID and title. It restores the previous flags and position on return and unloads
  itself on return, window destruction or a failed entry. The script runs from an anonymous
  file. There is no installed script or window rule. A focused full-screen app can still cover
  the video on KWin.
- The script needs access to KWin scripting on the session bus. Flatpak skips it. Without that
  access, and on other Wayland desktops, the compositor chooses placement and stacking.
  KWin 6.8 offers no dedicated picture-in-picture protocol. Plasma shell roles do not provide
  a normal window with Keep Above, and layer shell would require a separate video surface.
- Windows uses the monitor work area. X11 uses monitor bounds with space for a panel.
  Both request the normal desktop's always-on-top level. The compositor controls stacking
  over full-screen apps and the lock screen.

**As built.** The player shows a skip button during an intro, recap, or credits cue. Server
markers take precedence when an AniSkip cue of the same kind overlaps. Automatic skipping is
an opt-in setting for each cue kind. The player starts resolving Up next at 80% of server
playback, checking the play queue before looking for the following episode. It offers the
resolved item at the credits marker when that marker falls after the prefetch point, or in the
final 30 seconds from 80% onward. Auto-play is off by default. When enabled, the offer starts a
cancellable ten-second countdown that pauses with playback or buffering.

**As built: what stays and what rests.** The controls hide one second after the last movement, key
or button. The timer starts again instead of hiding while the film is paused, the pointer is on a
control, a menu or the episode list is open, or keyboard focus shows. The pause screen comes after
1.5 s of an untouched pause, and only over a film or an episode: not over live TV, trailers, music
or picture in picture, and not while a menu or the list is open. Play, any key and any pointer
movement on a control end it at once. A pointer that only lies on a control, such as after a click
on Pause, does not hold it back.

**As built: the episode list.** It uses the seasons the title page has already loaded. When the
player was opened from somewhere else, it asks once for the title, at the first need. Choosing an
episode follows the rules of "next": a streamed episode is searched the same way, and a library
episode opens from the same server or folder as the one playing when that place has it. Spoiler
protection hides titles and pictures of episodes that are neither watched nor playing. L opens and
closes the list.

**As built: which tracks play.** Settings, Playback, Audio and subtitles holds the audio language
and the subtitle language, both English at first, when subtitles show (always, only over foreign
audio, only signs and songs, off) and their size. A pick in the player, with the panel or with a
key, is stored for the profile and the title and wins over them the next time. Pasted links start
without subtitles until some are picked, and an online stream chosen as subbed keeps its own audio.
The rules are in [2.12](2-core-subsystems.md#212-mpv-integration).

**As built: loudness.** The volume runs to 150 %. A held key or a turning wheel stops at 100, and
only a new press or a short pause goes on from there. The volume and the mute state last
until the app closes, as before. How the sound is made louder is in
[2.12](2-core-subsystems.md#212-mpv-integration).

### 6.7.3 Special playback

- **Watch together:** the chat panel of [6.6.16](#6616-akaru-link-profiles-and-first-run), plus a
  participants strip at the top right while a party runs.
- **Live TV:**
  - the seek bar spans the current programme, with a marker at the live edge;
  - a "Live" label jumps back to live.

  **As built (Slint).** The time reads "Live", or "Live · 04:12 behind" when the stream has a
  seekable buffer. The seek bar shows only then, spanning the buffer the server's playlist
  exposes. Previous and next, their shortcuts and the media keys change channel through the
  lineup, releasing the current tuner before tuning the next. Leaving the player releases the
  tuner. Live streams pass through the local relay with the server's own headers, so no token
  appears in a URL.

### 6.7.4 Per-platform input

**Touch**
- A tap toggles the controls; they hide again after 3 s.
- A horizontal swipe seeks, as in Seanime.
- A pinch switches between fitting and filling the screen.

**TV**
- Controls hide after 4 s.
- D-pad and remote keys:

  | Key | Action |
  |---|---|
  | Select | Play and pause |
  | Left / Right | Seek 10 s; hold to scrub with previews |
  | Up | Focus the control row |
  | Down | Open the chapters and episodes strip |
  | Back | Hide the controls, then stop |

**Apple**
- The same chrome, in SwiftUI above the video layer ([part 1, section 1.9.1](1-architecture-and-ffi.md#191-apple-swiftui-with-appkit-and-uikit)).
- System picture in picture and Now Playing.

**Departures.** The touch and TV timings, the TV key map, and Up next are Akaru's; everything
else is Seanime's.

## 6.8 Interaction

### 6.8.1 Keyboard

**Global**

| Keys | Action |
|---|---|
| ⌘J on macOS, Ctrl+J elsewhere; Q | Spotlight |
| S | Spotlight; on the Search page, its search field |
| ⌘E on macOS, Ctrl+E elsewhere | Advanced search |
| Paste a magnet link outside a text field | Magnet flow |
| U, Space | With an external player past 70 %: sync progress, play next |
| Alt+← / Alt+→; on macOS also ⌘[ / ⌘] and ⌘← / ⌘→; mouse back and forward | History back, forward |
| ← / → in a focused rail | Previous, next position |
| Ctrl or ⌘ with = / − / 0 | Interface zoom ([6.11](#611-interface-settings)) |

**Reaching every control on the desktop**
- Arrows move through a page's own rows (cards, shelves, settings). The bar is part of that graph.
- A page opened with the pointer shows no focus. The first arrow key, or A on a controller, shows it
  without moving: at the row the page prefers, otherwise at its first row that holds something.
- Tab and Shift+Tab walk every button, field, tab and switch in reading order, also those that have
  no place in the graph. Arrows then move to the nearest control in that direction. Going past the
  edge, or Escape, hands the keyboard back to the rows.
- Tool pages (Downloads, Auto downloader, Match inbox, Statistics, Accounts) have no rows. There the
  arrows always move between controls and scroll the page where nothing is left to reach.
- An open sheet takes the focus, keeps Tab and the arrows inside, closes with Escape and returns the
  focus to the control that opened it. No key reaches the page behind it. A sheet built around one
  list, such as the source browser, gives the arrows to the list until Tab moves to a control.
- When the focused control disappears, the nearest one takes over.
- In a reader, Tab shows the bottom bar and walks its buttons.
- New controls use the shared parts (`Button`, `IconButton`, `PressArea`, `SheetFocus`), which bring
  their own keys and ring. `review_shots/access.rs` opens every page, menu and sheet and fails when
  something clickable has no name, no role or no way to focus it. It knows controls by the names of
  their elements, so it checks only in the live build or one made with `SLINT_EMIT_DEBUG_INFO=1` and
  skips everywhere else.

**Player**, Seanime's defaults (`features/video-core/video-core.atoms.ts`):

| Keys | Action |
|---|---|
| Space, Enter | Play, pause |
| ← / → | Seek 2 s |
| A / D | Seek 30 s (D skips an opening or ending while inside one) |
| Q / E | Previous, next chapter |
| ↑ / ↓ | Volume ±5 % |
| Shift+↑ / Shift+↓ | Volume, the same steps |
| M | Mute |
| J / K | Cycle subtitle, audio track |
| G | Toggle shaders |
| B / N | Previous, next episode |
| L | Episode list |
| F | Full screen |
| P | Picture in picture |
| [ / ] | Speed ±0.1 |
| I | Save a picture of the video in Pictures/Akaru |
| H | Characters |
| Z | Playback details |
| Home / End | Start, end |
| 0–9 | Jump to 0–90 % |
| , / . | Step one frame |
| Esc | The Esc steps in [6.7.1](#671-containers) |

**Manga reader** (3.1), Seanime's defaults (`app/(main)/manga/_lib/handle-chapter-reader.ts`):

| Keys | Action |
|---|---|
| [ / ] | Previous, next chapter |
| ← / → | Previous, next page |
| ↑ / ↓ | Scroll 100 px |
| U | Update progress and go to the next chapter |
| B | Show or hide the bottom bar |
| M | Cycle reading mode |
| D | Cycle direction |
| F | Cycle page fit |
| S | Cycle page stretch |
| Shift+← / Shift+→ | Double-page offset |
| Ctrl or ⌘ with + / − / 0 | Zoom |

Manga home is drawn by the Home of the [chosen style](#6611-styles): its opening turns through what
the person reads and what is trending, above Continue reading, New chapters, local manga, AniList
lists grouped by status and trending manga. Manga title pages follow Seanime's entry page: the banner header with cover, AniList
progress and list status, release month, score, genres, rankings and synopsis, a ⋮ menu (Open on
AniList, Fix match, Refresh source), and a Characters column beside the chapters on windows
1280 px and wider (below them on narrower windows). Above the chapters sit the Source picker,
Refresh source and Fix match, which opens a dialog to search the source and pick the right
title; Group and Language filters appear when a source offers more than one. The chapter card
has Unread only (on when unread chapters exist, oldest first) and Show downloaded, a chapter search,
a table of ten chapters a page with Name, Group, Language and Number columns, a download
button with live progress per provider chapter, and checkboxes for Download selected
chapters. Continue reading (Start reading with no progress) sits beside the Chapters heading.

The full-window reader opens in long strip, left to right, with contain fit, stretch off, page gap
and page gap shadow on, the progress bar off and 100% zoom. It also offers single and double
pages. Pages fill the window above Seanime's bottom bar: close, title, previous and next chapter
around the chapter number, a page badge (3-4 / 30 on a spread) that opens a page picker, the
current layout as icons (select it for the mode, fit, zoom, stretch and direction), and the
settings button. Settings opens Seanime's drawer: Reading Mode, Offset (double page), Page Fit,
Zoom, Page Stretch, Restore defaults, Page Gap, Page Gap Shadow, Reading Direction, Progress Bar
and the keyboard shortcuts. The progress bar is a row of page segments above the bottom bar, or at
the window edge when B hides it, on windows 1024 px and wider. The reader saves the current page
and settings to the active profile and advances chapter progress on the last page or when you
press U. Escape closes the open preview, picker or settings sheet first, then returns to the page
that opened the reader.

Both readers share their motion. The bottom bar fades and slides out with B and returns when
the pointer reaches the bottom edge. Settings and pickers open as blurred sheets, and the chosen
words in them glow. In paged mode a drag moves the page with the pointer; a drag of 40 px, a
click on either half or a wheel step turns it, and the new page slides in. Key scrolling glides.
Dragging the scrubber previews a page and only the release moves to it. The stored position
changes once, at the turn: every slide, glide and zoom only shifts what is drawn. In Pages mode
the book reader ends a page at its last whole line and starts the next one with the line after it:
paper covers a line that does not fit, a picture that does not fit moves to the next page, and
turning back shows the same page again. When
the bottom bar comes or goes, a manga page eases to its new size, and a new chapter slides in from
the side it was opened from. A page or chapter that cannot load says so and offers Try again. Reduced
motion makes all of them instant, and nothing redraws while a page is still.


**Novels** sits beside Manga in the navigation. Both of its tabs are Discover pages in the chosen
style: an opening with the novels trending now, the shelves the reader is part of (reading status,
local EPUBs, installed providers), one row of genres, and the shelves of the
[novel catalogue](2-core-subsystems.md): Trending, Popular, Top rated, New, then *Became an
anime* for light novels and Korean, Chinese and Japanese web novels, then two genres. The genre row
filters every catalogue shelf below it. A shelf that is still loading, empty or failed says so in
its own place and never moves the others. A list that arrives changes its own row and no other
(`pages/shelves.rs`), so covers that are on show stay. The opening shows the books being read and
novels with a wide picture; the others only join while fewer than five have one. It keeps the one on
show while more lists arrive. The pictures before and after it are loaded ahead, here and on the
Manga page, so a turn never shows the cover first. The heading of a catalogue shelf opens the whole
list as a grid that loads more at its end and comes back to the same card. It holds the covers of
four rows around the window, and ends after four pages in a row that bring no new title. A heading
opens its list at once, also while its shelf is still loading or a new genre was just chosen; the
grid then starts with waiting tiles. The page waits at most 1.2 seconds for the reader's own
shelves; later ones are added above the catalogue. From then on it does not wait for a slow
catalogue either, as long as it has other books to show: the shelves of the catalogue stay as
waiting rows until they load.

A catalogue entry opens a title page with score, year, author, chapters, genres, other names and
similar novels. It looks for the novel in the installed providers and local files by itself. With an
edition of the same name, or a volume of it, the button says **Read** and opens the one in progress,
else the first unread one. Results under another name are never taken on their own: the button says
**Choose an edition** and leads to them, and the choice is remembered. Without any result **Find a
source** opens the novel sources of the Marketplace. Web novel entries name MangaBaka and open its
page; Discord knows only novels that are read, so these have no privacy button. The search in the row of tabs
asks the catalogue and the providers. The Extensions button opens the installed providers page.

A provider title shows the cover, backdrop, author, publication status, genres and synopsis.
When a provider declares category groups, a horizontally scrollable segmented pill row above
the parts filters entries by content kind (such as Main story, IF stories, Side stories,
Tanpenshuu and Extras); ungrouped or single-group providers omit this row. Beside the reading
action, the current category opens a searchable drawer showing only the active group's
top-level categories with thumbnails, chapter counts, read progress and an in-progress indicator.
Use the arrow keys to browse, Enter to select or Back to dismiss. A group with a single
top-level category needs no picker. Only the selected category’s parts appear above the chapter
table. **All** includes chapters filed directly under the parent and chapters in each part, in
the order supplied by the provider. Flat categories have no part tabs.

The artwork, description and table follow the selection. A part inherits missing artwork
and text from its parent, then from the work. The drawer, header and backdrop respect reduced
motion. Each profile remembers the last selection per provider and work. Without a saved
selection, the page opens at the part in progress. **Continue reading** selects the part of
the resumed chapter, falling back to the first unread chapter in the current selection.
Readers can search by title or number, show unread chapters, page through ten rows at a time,
download a chapter or open it in the book reader. Each chapter has its own saved position.

**Book reader.** Open **Books** from Manga to browse library folders, Jellyfin and Emby Books
libraries and Book catalogs. Find EPUBs and CBZ comics in the library,
or add an OPDS catalog by URL with optional Basic credentials. The app opens CBZ comics in
the manga reader. Downloaded books and chapters appear in Downloads → Saved.

The EPUB reader reflows headings, paragraphs, emphasis, quotations, lists and images. It
shares the manga reader's chrome: the page fills the window and a 48 px bottom bar carries
close, the work's title, previous and next arrows around the current chapter or section, the
section scrubber, a percentage badge that opens the table of contents, read aloud, a summary
of the reading mode, font and theme, and the settings cog. A 2 px line along the bar shows
progress. The settings drawer uses the manga reader's cards: reading mode, a theme tile for
Dark, Sepia and Light, steppers for font size, line spacing, margins and text width, reset to
defaults, read aloud and the keyboard shortcuts. In paged mode a click on the left or right
of the page turns it. The position is saved at a block within the current spine item. In a
provider chapter the arrows and `[` `]` open the previous or next chapter in place, and the
last page continues into the next chapter. Left/Right and Page Up/Page Down turn pages, Space
advances, the brackets change sections in an EPUB, and Escape closes the reader. **Match on AniList** on a
book in Books associates a volume or chapter number with an AniList light novel.
Finishing it queues progress that only advances the associated number.

**Settings → Reading** keeps manga layout defaults and book font size, line height, margins,
width, mode and theme per profile. Book themes are Dark, Sepia and Light.

**Read aloud** appears in EPUBs and text chapters with readable content. Choose a local
model in the reader or in **Settings → Reading → Novels → Read aloud**. The first setup
shows the size, license and computer fit of Kokoro 82M and both Qwen3-TTS sizes. The
Stats charts compare memory, processor threads, graphics memory and free disk space with
the selected model’s requirements. Download progress includes a cancel action. Partial
downloads can resume, failed transfers can retry and deleting files requires confirmation.

Choose a voice by language, accent and gender, or preview a sample sentence. With an
installed voice, **Read aloud** opens the listening controls. Press Play to start at the
current paragraph or click a sentence first. In both reading modes a faint accent marks
the line under the pointer. Clicking while listening jumps to that sentence and keeps
playing. Before playback or while paused, the chosen sentence stays marked until Play.
Paragraphs with inline emphasis use the start of the paragraph. In paged mode the edges
and arrow keys still turn pages. Closing the controls restores click-to-turn across the page.

The reader offers pause, resume, sentence navigation, voice selection and speed in a
60 px floating `CapsuleToolbar` pill. Narration
skips illustrations and continues through the book’s sections and the provider’s chapter
list. Follow text keeps the spoken line visible and glides to it. A faint band marks the spoken
line and glides to the next one. The current word uses the theme’s
brand accent with contrasting text. Each profile can disable highlighting, pick a colour
or restore the theme colour.

**Advanced** starts collapsed. It groups the device preference, processor thread limit,
sentence and paragraph pauses, and the number of sentences to prepare during playback.
Speed changes the pace while preserving pitch. Reading starts with the first piece of the first
sentence. Choosing another sentence discards the previous audio queue. The voice button reads
**Loading voice…** while the model loads, which starts as soon as the controls open. The sheet names
the voice and whether it runs on the graphics card or the processor.

**Pronunciation** sits beside **Advanced** and also starts collapsed. The reader writes a word or name
as it is printed and how to say it, for this novel or for every novel. Each profile has its own
list, and an entry can be removed from the same place. In a window lower than 800 px the list of
models makes way while either section is open, so its fields are visible at once.

**Rebinding**
- Every binding can be changed in Settings → App → Keyboard shortcuts.
- The key router scopes bindings by surface: player, reader, page and global.
- An inner surface's binding overrides an outer one only while the inner surface is open. Seanime's
  reader instead removes the palette's S binding when it closes; Akaru does not copy that.

**macOS menu bar.** Every global command also appears in the menu bar ([part 1, section 1.9.1](1-architecture-and-ffi.md#191-apple-swiftui-with-appkit-and-uikit)).

### 6.8.2 Pointer and touch

**Hover**

| Hover target | Effect |
|---|---|
| Poster card | the card popup (from 1024 px), then its trailer after 1 s |
| Episode card | sets the Home banner, after 600 ms |
| Discover hero | pauses rotation, and plays the trailer after 1 s |
| Rail icon | tilts |
| Collapsed rail item | tooltip after 50 ms |
| Button | scales (`press`) |

**Right-click**
- Opens the `MediaAction` context menu on cards, rows and episodes.
- Suppressed in the player, as in Seanime.

**Touch**
- No hover effects.
- A tap opens an item; a long press opens the context menu.
- Rails scroll with momentum and snap on release.
- Player gestures: [6.7.4](#674-per-platform-input).

**Double-click** in the player toggles full screen; the second click must come within 300 ms.

### 6.8.3 Focus

**Keyboard focus**

| Element | Focus style |
|---|---|
| Button | a 1 px ring in white at 40 %, with an offset; 2 px with Increase Contrast |
| Card | a 2 px `brand` ring; the card's popup opens, as on hover |

**TV and gamepad focus**: [6.3.4](#634-tv), handled by `akaru-focus`.

**Screen readers** (a departure; Seanime does neither):
- After navigation, focus moves to the page's first heading.
- Skip links jump past the navigation.

### 6.8.4 Transitions and scroll

**Transitions**
- Pages enter with `spring-page`. The rail, top bar and banners do not move.
- Tab panels use `tab-panel`: the old panel leaves before the new one enters.

**Scroll position**
- New pages open at the top.
- Back restores the previous scroll position and focus. Seanime Denshi restores scroll; Seanime's
  web build does not.

**Scroll-linked effects**: the banners in [6.5.4](#654-banners) and the title page info box in
[6.6.4](#664-title-page).

### 6.8.5 Preloading and instant play

**Warming title data**
- **Seanime's rule:**
  - fetch a title's data after 350 ms of hover, or 100 ms in its faster mode;
  - a budget of 10 requests, refilling every 6 s;
  - at most 24 requests queued;
  - data counts as stale after 10 s.
- **In Akaru**, a cached title opens in the next frame from the local store
  ([part 1, section 1.10](1-architecture-and-ffi.md#110-performance-budgets)). Warming fetches only
  what the store lacks, under Seanime's budget, to respect AniList's rate limit.

**Instant play.** Holding focus on an anime episode for 160 ms warms provider results for its
default streaming source. When playback reaches 80%, the player prepares the next episode for
the binge countdown.

**Images**
1. A gradient placeholder.
2. The image fades in and scales from 0.95 over 200 ms.
3. It is decoded at display size, off the main thread.

## 6.9 Akaru's own concepts inside the Seanime frame

The UX concepts from the original blueprint keep their substance and take Seanime's form:

1. **One title, every source.** Seanime's entry page already gathers library files, torrent
   search, debrid and online streaming for one anime. Akaru adds server copies and Akaru Link
   devices to the same page, in its Library view tab: each episode row carries a badge per copy,
   Play picks the best source by policy, and "Play from…" opens the source drawer
   ([6.6.4](#664-title-page)).
2. **Today.** Seanime's home shows what you are watching and what airs next. Akaru's home keeps
   that layout and adds server rows (continue watching across servers, next up, recently added)
   as home items the user can reorder or hide, through Seanime's home customization.
3. **Instant play.** When a card keeps focus or hover for 160 ms, the core pre-resolves its
   default source. Nothing visible changes; Play simply starts faster.
4. **Seamless binge.** Next-episode resolution at 80 %, intro and outro skipping from server
   markers, Jellyfin media segments and AniSkip, shown with Seanime's skip buttons.
5. **Spotlight.** Search across title sources or jump to a library, settings section or application
   action from one overlay ([6.5.15](#6515-spotlight)).
6. **Match inbox.** Seanime's unmatched-files and scan-summary pages are the model; Akaru adds
   the reason for each guess and one-key accept or fix.
7. **Hover previews.** Continue-watching cards show preview frames on hover on every desktop.
8. **Calm by default.** Banner trailers, autoplay and ambient artwork follow Seanime's settings
   and are easy to turn off; spoiler-safe mode blurs unwatched episode images and hides titles.

## 6.10 Fidelity and verification

Matching another product's feel needs references, not adjectives.

- **Reference captures.** Seanime 3.10.5 is run locally with a test AniList account and a
  fixture library. Every page in [6.6](#66-pages) that has a Seanime counterpart is captured at
  1280×800, 1920×1080 and 390×844, in its default theme, and stored under `design/reference/`
  with the Seanime version. Akaru's own pages (Libraries, Live TV, Music, Downloads, profiles)
  have no reference page; they are reviewed against the reference captures of the components
  they are built from ([6.5.17](#6517-components-akaru-adds)).
- **Side-by-side review.** Each Akaru page is captured with the same data at the same sizes and
  reviewed against its reference on layout (positions and sizes within 2 px at 1×), tokens
  (exact colours, type sizes, radii), motion (timings and curves from [6.8](#68-interaction)) and
  behaviour (hover, focus, scroll). Differences are either fixed or recorded as a departure with
  its reason.
- **Screenshot tests.** Slint renders headlessly with its software renderer in CI; SwiftUI views
  are snapshot-tested. Both compare against approved Akaru captures, so a regression is caught
  after the first review.
- **Token parity.** The tokens in [6.4](#64-visual-language) live in one generated module per
  frontend (`akaru-slint` design-system globals and `AkaruUI` constants) produced from one source
  file, so Slint and SwiftUI cannot drift.
- **Upstream changes.** When Seanime's interface changes in a way worth following, the reference
  captures are refreshed and the review repeated for the affected pages; Akaru does not track
  Seanime release by release.

## 6.11 Interface settings

Seanime's User Interface tab and its defaults carry over. Settings are per profile and stored in
the core. `ProfileSettings` stores interface and home layout together. It checks banner
opacity and interface zoom ranges before saving. The top-nav setting preserves a per-profile
override and defaults to hidden on TV and visible elsewhere.

### 6.11.1 Seanime's settings

**Theme**
- **Default:** background `#070707`, accent `#6152df`.
- **Akaru:** a preset ([6.11.4](#6114-presets)), or Custom with background and accent pickers.
  The preview and the saved theme use the same formula ([6.4.2](#642-themes)).

**Sorting**

| Setting | Default | Akaru |
|---|---|---|
| Continue watching sorting | Air date, newest first | adds "Last watched" |
| Anime library sorting | Title | |
| Manga library sorting | Title | |

**Banners**

| Setting | Default | Options or Akaru changes |
|---|---|---|
| Home screen banner type | Dynamic | Custom, None |
| Background image | none | a file picker instead of a path |
| Background image opacity | 10 % | |
| Banner image | none | a file picker instead of a path |
| Banner position | centre | |
| Banner opacity | 100 % | |
| Title page banner | Default | Blur when unavailable, Dim if unavailable, Hide if unavailable, Dim, Blur, Hide |
| Title page banner size | Large | Smaller |

**Tweaks**

| Setting | Default | Akaru |
|---|---|---|
| Remove genre selector | off | |
| Enable blurring effects | off | uses pre-blurred artwork |
| Title page blurred background | off | |
| Anime card unwatched count | off | |
| Manga card unread count | on | |
| Card glassy background | off | |
| Episode cards: legacy layout | off | |
| Episode items: hide summary | off | |
| Episode items: hide file name | off | |
| Disable carousel auto-scroll | off | |
| Smaller carousel episode cards | off | |

**Navigation**

| Setting | Default | Akaru |
|---|---|---|
| Navigation position | top | left, right and bottom are the other places |
| Navigation transparency | 40 % | 0 % is solid and turns the blur off |
| Navigation names | on hover | icons only, on hover or always |
| Unpinned menu items | none | Akaru's items can be unpinned too |
| Navigation preloading | Intent | the other options are Disabled, Faster intent and Viewport; it drives [6.8.5](#685-preloading-and-instant-play) |

**App tab**

| Setting | Default |
|---|---|
| Hide spoilers | off; its sub-options (thumbnails, titles, descriptions) on |
| Skip next episode (a spoiler sub-option) | off |
| Hide audience score | off |
| Adult content | off |
| Blur adult content | off |
| Disable card trailers | off |

### 6.11.2 Akaru's additions

| Setting | Default |
|---|---|
| Reduce motion ([6.4.7](#647-motion)) | follows the system |
| Interface zoom on desktop: 80–150 %, Ctrl or ⌘ with = / − / 0 | 100 % |
| Text size on phones and TV ([6.4.4](#644-typography)) | follows the system |
| Trailers on TV | off |
| Hero rotation | on |

Interface zoom replaces the browser zoom that Seanime users rely on.

### 6.11.3 What is dropped

- **Custom CSS** and **Mobile custom CSS.** Akaru has no CSS, and the theme and layout settings
  cover what these are mostly used for.
- **Seanime's stored settings that have no effect:** `animeEntryScreenLayout`,
  `sidebarBackgroundColor` and the custom background blur.

### 6.11.4 Presets

Each preset is a background and accent pair.

**Seanime's eight**, with Seanime's own preset renamed Default:

| Preset | Background | Accent |
|---|---|---|
| Default | `#070707` | `#6152df` |
| Midnight | `#000000` | `#5649bb` |
| Deep purple | `#0a050d` | `#8659c9` |
| Desert flower | `#090e11` | `#c08b57` |
| Pink | `#0f060c` | `#bb5889` |
| Sun | `#0b0803` | `#c17e21` |
| JJK | `#0c0d10` | `#8c1d1d` |
| Rainforest | `#050d0c` | `#1d975a` |

**Satra 2's dark palettes:**

| Preset | Background | Accent |
|---|---|---|
| Mono (Satra 2's Dark) | `#000000` | `#f3f4f7` |
| OLED | `#000000` | `#ededed` |
| Ember | `#14110f` | `#ff7e57` |
| Glacier | `#0e1319` | `#7cc4ff` |
| Forest | `#0e1411` | `#6bd6a0` |
| Plum | `#151118` | `#e29bf0` |

**Migration from Satra 2**
- A custom Satra 2 palette becomes Custom, keeping its `bg` and `accent`.
- A light palette kept in the profile's `legacy_light_palette` is shown as Custom with the light
  scheme, and the light scheme with the Default preset shows Paper (decision D16).

## 6.12 Decisions

| # | Decision | Recommendation | Alternatives |
|---|---|---|---|
| D14 | Shell on Apple platforms | **Decided:** Seanime's layout on every form factor except phones. macOS, iPadOS and tvOS use the rail; iPhone uses the bottom bar of D15 ([6.3](#63-shell-per-form-factor)) | Native chrome on iPhone and Apple TV with Seanime styling inside; native chrome everywhere |
| D15 | Phone navigation | **Decided:** a bottom bar on phones: Home, Libraries (or Schedule), My lists, Discover and More, with More opening Seanime's drawer. The native tab bar on iPhone; drawn in Slint on Android ([6.3.3](#633-phone)) | Seanime's own layout below 1024 px: an 80 px top bar with a hamburger that opens the left drawer |
| D16 | Themes | **Decided:** dark and light schemes, chosen per profile in Settings → Appearance and applied live. The scheme is a theme parameter and components use semantic tokens ([6.4.2](#642-themes)) | Dark only; hard-code dark |
| D17 | Trailers without a web view | **Decided:** never YouTube's embedded player. <ul><li>Server trailers first.</li><li>YouTube trailers come from a resolver script that Akaru maintains. It runs on the extension runtime (Boa) and updates through the marketplace without an app release.</li><li>Banner and card previews play muted in one low-resolution mpv instance shared by every banner and popup. The Trailer button plays in Akaru's own player.</li><li>If resolution fails, the artwork stays still and "Open on YouTube" is offered as an explicit link to the browser.</li><li>The resolver is off in store builds (D13).</li></ul> | <ul><li>`rustypipe`: GPL-3.0, but it links QuickJS, a C library.</li><li>Server trailers only.</li><li>YouTube's embedded player.</li></ul> |

## 6.13 The Slint frontend as built

`crates/akaru-slint` is the Linux desktop shell of [6.3.1](#631-desktop) on top of the `akaru-app`
facade. Music uses the same rail and history as the other pages. Its playback session belongs
to the router, so music continues when navigating between library and title pages. Rail entries
without a page show a toast that names the destination.

### 6.13.1 Router and back stack

- **Pages.** A akaru-app `Route` maps to a Slint page through `Page::from_route`. Home merges
  hubs from connected servers. Libraries enumerates the available shelves, and each library and
  title route preserves its server identity. Remote browse and playback calls run off the UI
  thread and return through the Slint event loop. Leaving or replacing a pending transition
  cancels its UI task, and a late response is discarded. `Route::Play` resolves through
  `App::prepare_play_link`. Routes for pages outside this build show a toast and keep the
  current page. Global Search opens its own controller, and Spotlight runs above the current page
  with the same profile-scoped search facade.
- **Controllers.** Each page except Discover has one controller (`pages::Controller`) that owns
  its models, its `akaru-focus` graph and its subscriptions. The router drops the previous
  controller when it shows a page, which cancels that page's view subscriptions.
- **History.** `History<Saved>` is a back stack with forward entries. Leaving a page, forward or
  back, records its scroll offset and focused item, and returning restores both, as
  [6.8.4](#684-transitions-and-scroll) requires. Escape (Back on a remote) asks the page first
  (close a menu, leave fullscreen, step back inside sign-in) and pops the stack only if the page
  does not consume it. Alt+Left and the back button of a mouse ask the page in the same way, so
  the whole list of a novel shelf closes before its page is left. Otherwise Alt+Left and Alt+Right
  move through history from any page. Pressed again while the page still loads, they go on from
  that page.
- **Deferred navigation.** Pages request navigation through `Context::open` and
  `Context::back`. These run on a zero-delay timer, so a controller is never replaced inside one of
  its own callbacks.
- **Discover** is the spike's AniList page. It keeps its own shell (`shell.rs`) and focus graph,
  and the router delegates keys to it while it is active. AniList cards do not open title pages
  yet: the catalog facade does not serve AniList titles.

#### 6.13.1.1 How to add a page, a link or a sheet

| File in `akaru-slint/src` | Holds |
|---|---|
| `navigation/page.rs` | `Page`, and `Page::facts`: its `PageKind`, the link it lights up and whether it shows one item. `Page::from_route` for deep links |
| `navigation/place.rs` | `Place`: every navigation link with its fixed number, and `Place::opens` |
| `navigation/launch.rs` | `ROUTES`, the table behind `--route` |
| `router/open.rs` | What a page loads first (`requires_load`, `load`) and the controller that shows it (`controller`) |
| `router/keys.rs` | `LAYERS`, the open sheets and menus in the order in which they take a key |
| `router/connect.rs` | The callbacks of the window and the commands of `Context` |

**A page.** Add its `PageKind` and mount it in `app.slint`. Add the variant to `Page`, its line in
`Page::facts` and its arm in `controller`. The build fails while one of the two Rust lines or its
idle test is missing. A page that needs data before it appears also gets a line in `requires_load`
and in `load`. A line in `ROUTES`, a case in `from_route` and an entry in Spotlight are optional.

**A link.** Add the name with a free number to `places!` and say in `Place::opens` what it does. Use
the same number in the `Navigation` model. A test finds numbers that only the interface knows. A
number is never used twice.

**A sheet.** Write a function that returns `None` when the sheet is closed, `Some(true)` when it used
the key and `Some(false)` when a text field should have it. Its position in `LAYERS` decides who
gets Escape first. Add the sheet at the same position to `review_shots/overlay_order.rs`, which
opens all of them and closes them one by one.

### 6.13.2 Focus

Every page builds its graph through `focus::PageFocus`: the sections of the navigation are shared
chrome, and the page adds content rows (rails, a grid with its column count, tabs, chips, action
rows). The first arrow key reveals focus without moving it, as in
[6.8.3](#683-focus). Arrows then move through the graph, with per-row memory. Moving past the edge
of the page where the navigation stands reaches it. A text field (library
search, sign-in fields) claims the keyboard while it has focus; arrows leave it only at its row
boundary. The player builds a bare graph over its controls row and its open menu, with no chrome.

### 6.13.3 Models and artwork

- **DiffModel.** Every collection on screen is a `DiffModel` bound to a akaru-app view (part 1,
  section 1.8.5). Home rails, the library grid and the title page's episode list therefore update
  row by row. Pages observe the row changes and rebuild their focus rows only when the structure
  changes.
- **Artwork store.** Server artwork uses `App::artwork` and the profile-scoped akaru-images
  disk cache. Offline and Discover artwork use the loader's HTTP client and cache.
  `artwork_store.rs` limits concurrent requests to eight and keeps decoded images in a
  384 MiB LRU. A server artwork key identifies the server, path and slot type. When a request
  finishes, only rows that use its key receive an image update.

### 6.13.4 Library grid virtualization

- **Windowing.** The library page is a `VirtualGrid` with Seanime's breakpoints from
  [6.5.7](#657-grids) (2 to 8 columns, 16 px gaps). It instantiates a fixed pool of card slots,
  the rows in view plus two, and recycles them by index as the page scrolls. It reports the first
  and last items of that pool (`window-changed`) whenever they change.
- **Viewport.** The controller passes those to `CollectionView::set_viewport`. It calls
  `load_more` itself as soon as its fetch window (the visible rows plus two) reaches the loaded
  end. The section header reads `CollectionView::total_count()` directly. A request failure
  leaves the loaded cards in place and the next viewport update can retry the failed page.
  Server libraries offer catalog order, title and newest sort. The offline catalog also
  offers name search and score sort.
- **Artwork.** Posters in the fetch window are requested. Images more than four rows outside the
  window are released, so memory stays bounded however far the grid is scrolled.
- **Measured.** On the synthetic 1,000-title collection, scrolling at a constant 3,000 px/s
  through 36,000 px took per-frame work (events, timers, layout, model updates and a full
  software render) of median 6.4 ms and maximum 8.3 ms at 1440×900, and median 9.2 ms and
  maximum 12.6 ms at 1920×1080. No frame went over the 16.7 ms budget, and no artwork request was
  still pending at the end. The GPU renderer only lowers the render share.

### 6.13.5 Title page

The title page follows [6.6.4](#664-title-page):

- a custom banner with its gradients behind a cover sized by breakpoint (150, 200 and 270 px);
- the title, metadata and progress ("3/12");
- the play button labelled with the next episode;
- action buttons from `App::actions`, including their disabled reasons;
- season and tab segments;
- an "Up next" row of the next four unwatched episodes;
- the episode grid (1 to 4 columns by breakpoint), with watched episodes dimmed.

Actions run through `App::perform` and update the page in place. Season selection binds the
corresponding episode view, and each episode retains its server item key. Play resolves that
item or the movie through the media facade. Continue watching uses the same path and resumes
from the server bookmark. Offline titles open the clip supplied with `--clip` or `--play`.

Opening the item that already plays leaves the film as it is and closes whatever lay over it.
The local relay asks a server again after 0.25, 0.75 and 2 seconds when it is busy (429, 500,
502, 503 or 504) or cannot be reached. When that is not enough, or a film breaks off before
its end, the player prepares the same version again at the position it had reached, at once
and once more after three seconds, and says "Reconnecting…". Only then does the failure dialog
name the cause; "Try again" takes the same way. A film that broke off never counts as watched
and never starts the next episode.


### 6.13.6 Player

- **Presenter.** One `PlayerHost` lives for the life of the window. A window takes one rendering
  notifier and presenter frame hooks cannot be removed, so the host attaches the akaru-present
  OpenGL underlay once, the first time the player opens. Its single frame hook drives whichever
  player page is current. Outside the player the underlay is hidden
  (`GlUnderlayPresenter::set_visible(false)`), so a stale frame never shows behind other pages.
- **Window.** The window background switches to the `Overlay.dark` token on the player page.
- **Parts.** `pages/player.rs` owns the session and the page. Each rule that needs no window has
  its own small file below it, with its tests: `controls.rs` (which buttons a look has, in walking
  order), `rest.rs` (when a pause rests), `loud_stop.rs` (the stop at 100 %), `clock.rs` (times and
  the time it ends), `sound_and_text.rs` (track names and tuning), `track_memory.rs` (what was
  picked for a title) and `shelf.rs` (the episode list). `player_test.rs` drives a real, silent mpv through the pointer, the keyboard
  and every look.
- **Chrome.** The chrome follows [6.7.2](#672-controls):
  - back, the series and episode title;
  - play and pause, previous and next, volume, and the time;
  - one menu for audio and subtitles listing the session's tracks, with codec and channels;
  - fullscreen;
  - a seek bar split at the marker segments (intro, credits), with a buffered range and
    local-file thumbnail previews from the akaru-player thumbnailer while scrubbing.
- **Behaviour.** The chrome hides after one second without input, and moving the pointer 15 px
  reveals it. Keys go through the akaru-player keymap while no menu is open and focus is hidden;
  otherwise arrows move focus through the controls.
- **Server media.** The player uses the selected delivery method, source, start time, tracks
  and markers returned by `App::prepare_playback`. For remote media mpv gets opaque loopback
  URLs. A per-playback relay forwards ranges and supplies the facade's request headers only
  after checking the server scope. It validates each redirect and rewrites HLS segments, keys
  and child playlists to loopback URLs. Subtitle requests take the same path. The frontend
  passes the whole-title position to a serial reporter, including the offset of the current
  part. Start, pause, resume, seek and stop are immediate. Steady reports run every ten seconds.
  EOF or stopping at 90 percent completes the item, with backend-specific watch handling.
- **Command line.** `--play PATH` opens a local file straight into the player.
- **Measured.** A 60 s 1080p 23.976 fps H.264 test clip played in the real window on KDE Wayland
  (Radeon RX 9070 XT, VA-API copy decoding): 462 of 462 expected frames presented, with no output,
  decoder or delayed drops, and a slowest interface render of 21.4 ms. The Phase 1 Linux
  dev build presented all 270 expected frames of a 720p24 local fixture after warm-up.
  VA-API copy decoding reported zero output, decoder or delayed drops. The compositor stops
  sending frame callbacks while the session is locked, so measurements need an unlocked session.

### 6.13.7 Sign-in

- **Flows.** The sign-in page runs the akaru-app account flows:
  - a Plex PIN shown with its link, polled every 2 s; the first owned server is selected, or the
    first shared one when the account owns none;
  - Jellyfin or Emby by address, username and password;
  - Jellyfin Quick Connect, showing the code while it is polled. When the code runs out the page
    says so and offers a new one.
- **Layout.** One `StepCard`, on its own or embedded in Settings, with the kinds of server as
  `ChoiceRow`s.
- **Validation.** An address must start with `http://` or `https://` and is rejected before any
  request otherwise.
- **Accounts store.** Slint opens one `App` at
  `$XDG_DATA_HOME/akaru-next/interface/accounts.redb`, defaulting to
  `~/.local/share/akaru-next/interface/accounts.redb`. Tokens stay in the desktop keyring
  through `DesktopSecretStore`. Startup restores servers for the active profile, and a first
  launch goes to sign-in. Success opens the connected Home page. `--offline` and ordinary
  screenshots use a temporary folder for the profile database and the downloads, and an in-memory
  secret store.


### 6.13.8 Tokens

Colours come from the generated `Theme`, `Tokens`, `Hues` and `Overlay` globals. `Overlay` (light
white, dark black and the `#0c0c0c` fade) carries the player and modal scrims; akaru-theme
generates it for Slint only so far.

### 6.13.9 Screenshot mode and benchmarks

- **Headless capture.** `akaru-slint --screenshot PATH --size WxH --route ROUTE [--keys
  down,right,enter,...] [--clip PATH]` renders headlessly with the software renderer on a fake
  clock.
  - **Routes:** `home`, `libraries`, `library[:id]`, `discover`, `title[:index]`, `player` and
    `sign-in`.
  - **Readiness:** the capture renders every frame and waits until artwork and the player's
    still frame are ready.
  - **Keys** are sent with 400 ms gaps, so focus states and menus can be captured.
  - **Loopback regression.** The Slint integration test replays a Jellyfin password login,
    Home, library paging and artwork, title playback and the reported timeline against a
    loopback server. Set `AKARU_SKELETON_SCREENSHOTS` to an output directory to capture
    its Home, Library, Title and Player at 1440 × 900. The fixture generates a test clip
    with FFmpeg during the run.
  - **Player page:** the capture shows a still decoded by the thumbnailer instead of live video.
- **Scroll benchmark.** `--scroll-bench SECONDS` on a library route scrolls the grid at
  3,000 px/s.
  - **In the real window,** it reports frame intervals and render times from the rendering
    notifier. The Phase 1 dev build rendered 319 frames over 12 seconds at 1920 × 1080.
    The median interval was 36.84 ms and seven intervals exceeded 1.5 times the median.
  - **With `--screenshot`,** it reports per-frame work under the software renderer and captures
    the final position.
