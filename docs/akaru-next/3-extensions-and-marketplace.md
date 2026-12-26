# Part 3: Extensions and marketplace

[Back to the blueprint index](README.md)

- [3.1 What the marketplace actually uses](#31-what-the-marketplace-actually-uses)
- [3.2 The Akaru extension model](#32-the-akaru-extension-model)
- [3.3 Runtimes](#33-runtimes)
- [3.4 Host API and the Seanime compatibility layer](#34-host-api-and-the-seanime-compatibility-layer)
- [3.5 Plugins: hooks and native UI](#35-plugins-hooks-and-native-ui)
- [3.6 Permissions and consent](#36-permissions-and-consent)
- [3.7 Marketplace client](#37-marketplace-client)
- [3.8 The default Akaru marketplace and its translation pipeline](#38-the-default-akaru-marketplace-and-its-translation-pipeline)
- [3.9 Developer experience](#39-developer-experience)
- [3.10 Threat model](#310-threat-model)

## 3.1 What the marketplace actually uses

Every entry of the referenced marketplace
(`Bas1874/Seanime-Marketplace/…/Marketplace/Main.json`) was fetched on 2026-12-10, along with all
300 manifests and payloads (8.7 MB). The file is a bare JSON array; entries add community fields
to Seanime's manifest (`flags`, `flaggedBy`, `permalink`, `workingTag`, `brokenTag`,
`deprecatedTag`, `tags`, `scannedOnVersion`, `lastWorkingVersion`, `stars`, `threadId`,
`addedAt`, `updatedAt`, `official`). 46 entries have an empty `payloadURI` and carry the code
inside the manifest at `manifestURI`. 289 were scanned against Seanime 3.10.5.

| Type | Count | Working | Broken | Deprecated |
|---|---:|---:|---:|---:|
| Plugin | 103 | 94 | 0 | 2 |
| Online streaming provider | 76 | 39 | 19 | 5 |
| Manga provider | 74 | 27 | 4 | 1 |
| Anime torrent provider | 30 | 23 | 2 | 0 |
| Custom source | 17 | 12 | 4 | 0 |
| **Total** | **300** | 195 | 29 | 8 |

224 are TypeScript and 76 JavaScript. 283 manifests are hosted on `raw.githubusercontent.com`.

**Host API usage** (number of extensions whose code references the API)

| API | Providers (197) | Plugins (103) | What it means for Akaru |
|---|---:|---:|---|
| `fetch` | 196 | 55 | Core of every provider |
| `LoadDoc` / `Doc` (cheerio-like HTML) | 68 | 8 | Must be complete and faithful |
| `$getUserPreference` / `{{field}}` placeholders | 22 / 20 | 22 / 10 | Config injection must match Seanime |
| `$store` | 23 | 36 | In-memory shared store |
| `$scannerUtils`, `$habari`, `$torrentUtils` | 11, 9, 2 | 1, 1, 0 | Parser and matching helpers |
| `CryptoJS` | 9 | 1 | Seanime's AES variant, not real CryptoJS |
| `$sleep`, `setTimeout` | 9, 5 | 3, 21 | Timers |
| `Buffer`, `atob`/`btoa`, `TextEncoder` | 9, 7, 3 | 17, 4, 0 | Node-style polyfills despite the "no Node APIs" docs |
| `eval` / `new Function` | 7 | 2 | Unpacking obfuscated players |
| `ChromeDP` (headless Chrome) | 5 | 0 | Decision D9 |
| `$ui.register` | — | 101 | Plugin UI entry point |
| `ctx.state` / `ctx.toast` / `newTray` | — | 72 / 68 / 67 | Mappable to native UI |
| `$storage` / `$anilist` / `$database` | — | 67 / 39 / 27 | Scoped data APIs |
| `ctx.dom` (DOM manipulation) | — | 64 | Not possible natively |
| `ctx.screen` | — | 57 | Route mapping (`/entry` 16, `/manga/entry` 7, `/webview` 5) |
| `$app.on…` hooks | — | 34 | Hook bus |
| `ctx.action` buttons and menu items | — | 24 | Native action surfaces |
| `newWebview` | — | 21 | Not possible natively |
| `ctx.playback` / `mpv` / `videoCore` | — | 12 | Player facade |
| `$os`, `$filepath`, `$io` | — | 5 | Desktop only, permission-gated |
| `newCommandPalette` | — | 4 | Spotlight provider |
| `require` | 0 | 0 | Not needed |

184 of the 197 providers declare `class Provider`. Plugin hook use concentrates on AniList entry
and collection events: `onPreUpdateEntryProgress` and `onPostUpdateEntry` (11 each),
`onGetAnimeCollection` (11), `onPreUpdateEntry` (10), `onPostUpdateEntryProgress` (10),
`onGetRawAnimeCollection` (9), then deletes, repeats, cached collections, Discord presence and the
airing schedule.

**Conclusions that shape the design**

- **Providers are highly portable.** 192 of 197 need only `fetch`, HTML parsing, crypto, a store,
  helpers and polyfills, all of which a native host can provide. The other 5 need a headless
  browser.
- **Plugins split in two.** 28 of 103 use neither DOM manipulation nor webviews and can run
  fully with native UI. 75 use one or both (64 DOM, 21 webview, 10 both); some of them use the
  DOM only for cosmetic style injection and degrade gracefully, the rest cannot work in a native
  app. The translation pipeline classifies each one.
- **Status data exists upstream.** Working, broken and deprecated tags, VirusTotal scan counts
  and last working versions are already maintained by the community and feed Akaru's index.


## 3.2 The Akaru extension model

**Kinds**

| Akaru kind | Seanime equivalent | Contract |
|---|---|---|
| `anime-torrent-provider` | `anime-torrent-provider` | `search`, `smartSearch`, `getLatest`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getSettings` |
| `onlinestream-provider` | `onlinestream-provider` | `search`, `findEpisodes`, `findEpisodeServer`, optional `getEpisodeServers`, `getSettings` |
| `manga-provider` | `manga-provider` | `search`, `findChapters`, `findChapterPages`, `getSettings` |
| `novel-provider` | none | `search`, `findNovel`, `findChapters`, `findChapterContent` |
| `catalog-source` | `custom-source` | Media lists, details, metadata for media outside AniList |
| `metadata-provider` | none | Episode metadata, artwork, markers |
| `tracker` | none (an unused interface exists in Seanime) | Push and pull list entries |
| `release-feed` | none | RSS-like release feeds for the auto-downloader |
| `plugin` | `plugin` | Hooks, native UI surfaces, scoped APIs |
| `palette` | none | A colour palette for the design tokens (data only, no code) |

Built-in sources implement the same contracts: AniList is a `tracker` and `catalog-source`, ani.zip
and AniSkip are `metadata-provider`s, RSS is a `release-feed`. Built-ins are compiled Rust, but
they pass the same conformance tests as extensions.

### Native novel providers

A novel provider defines a JavaScript or TypeScript `Provider` class. Set `novelKind` on the
Seanime manifest to `light-novel` or `web-novel`. Providers without this field appear under
**Web Novels**. The four reading and search methods are required. The optional `listNovels`
method populates a shelf when the reader opens the tab or clears a search.

| Method | Argument | Result |
|---|---|---|
| `listNovels` | None | Array of `{ id, title, synopsis?, cover?, banner? }` |
| `search` | `{ query: string }` | Same result shape as `listNovels` |
| `findNovel` | Novel ID | `{ id, title, author?, synopsis?, cover?, banner?, anilistId?, genres?, status?, groups?, categories? }` |
| `findChapters` | Novel ID | Array of `{ id, title, number?, category? }` in reading order |
| `findChapterContent` | Chapter ID | HTML string or `{ html, baseUrl? }` |

IDs are stable opaque strings. Use unique chapter IDs across the provider. A novel may declare
top-level `groups` (`{ id, title, order? }`) to sort categories into pill tabs above the entries.
Each group requires a non-empty unique `id` and `title`. A chapter's `category` is the ID of an
item in the novel's `categories` array. Each category has
`{ id, title, description?, cover?, banner?, anilistId?, order?, parent?, group? }`. An integer
`order` sorts ascending, with unspecified items last in provider order. `parent` can name
another category ID, and `group` can name a declared group ID; unknown `group` IDs fail
validation with a typed host error (`UnknownCategoryGroup`). When groups are declared, any
top-level categories without a `group` are placed under **Other**, while extensions without
groups omit the group pill row. Chapters with missing or unknown category
IDs are grouped under **Other chapters** when categories exist. The reader accepts unsigned
integer chapter numbers, a list of strings for `genres` and a string for `status`.

Use HTTP or HTTPS image URLs or a bundled image such as `asset:covers/first.jpg`. For a missing
cover or banner the app can look up the numeric `anilistId` of the selected category or novel
through the public AniList manga title query. A category inherits missing art and description
from the novel. The reader parses chapter HTML into reflowable blocks.

#### Installing a local novel package

Choose **Extensions → Install from folder**, select the directory containing `manifest.json`
and review the requested permissions. Select **Install** to copy the package into the current
profile. Local packages are unverified. For a new development build, uninstall the old copy
and install the folder again.

```json
{
  "id": "sample-library",
  "name": "Sample Library",
  "version": "1.0.0",
  "type": "novel-provider",
  "novelKind": "web-novel",
  "language": "javascript",
  "payloadURI": "provider.js"
}
```

Place the script named by `payloadURI` beside the manifest. An inline `payload` is also
accepted. The optional `assets/` directory holds text, JSON and images. Akaru snapshots
the files for permission review and commits them with the script on approval. Each installation
has an independent read-only store. Uninstalling removes its files.

- `$akaru.assets.readText("chapters/first.html")` returns UTF-8 text synchronously.
- `$akaru.assets.readJson("catalog.json")` parses the text as JSON and returns its value.
  Invalid paths, missing assets, invalid UTF-8 and malformed JSON throw errors.
- Use paths relative to `assets/` with forward slashes. Empty segments, `.`, `..`, absolute paths,
  backslashes, colons, control characters, symlinks and special files are rejected.
- The manifest and script each have an 8 MiB limit. Assets are limited to 64 MiB per file,
  128 MiB total, 16,384 files and directories, 32 path components and 1,024 UTF-8 bytes per path.
  The artwork decoder accepts up to 32 MiB and 8,192 pixels per edge.

LNReader uses a bundled TypeScript class with a default export. An adapter could map
`searchNovels` to search, split `parseNovel` into details and chapters, and use `parseChapter`
for HTML. To support existing plugins it would also need LNReader's fetch and Cheerio
compatibility APIs, optional `parsePage`, filters, and a way to expose `popularNovels` for source
browsing. Those host APIs and the module loader would need their own compatibility tests.

**Local Re:ZERO web novel**

The [Re:ZERO provider](../../extensions/rezero-web-novel/README.md) builds a private package
from a local PDF and ZIP collection with `scripts/build-rezero-extension.sh`. Its catalogue
places arcs under **Main story** (with phases, interludes and arc side stories as parts under
their parent arcs), splits each alternate route under **IF stories**, and separates
**Side stories**, **Tanpenshuu** volumes and **Extras**. Official publisher covers and
backdrops are bundled at build time, with AniList light novel, Ex and Tanpenshuu entries as
fallbacks. The provider searches a chapter index and reads the selected chapter’s HTML on
demand. The archive and generated assets stay outside the published source.

**Manifest** (`akaru-ext.toml`)

```toml
id = "dev.example.releases"
name = "Example Releases"
version = "1.4.0"
kind = "anime-torrent-provider"
api = 1
runtime = "js"
entry = "main.js"
languages = ["multi"]
authors = ["example"]
license = "MIT"
homepage = "https://example.dev/releases"

[permissions.network]
domains = ["releases.example.dev", "*.cdn.example.dev"]
reason = "Search and fetch release listings"

[[config]]
key = "mirror"
label = "Mirror"
type = "select"
default = "https://releases.example.dev"
options = [
    { value = "https://releases.example.dev", label = "Primary" },
    { value = "https://mirror.example.dev", label = "Mirror" },
]

[[config]]
key = "apiKey"
label = "API key"
type = "secret"
required = false

[compat.seanime]
id = "example-releases"
version = "1.4.0"
manifest = "https://raw.githubusercontent.com/example/ext/main/manifest.json"
mode = "shim"

[integrity]
sha256 = "<hex>"
```

- `id` is reverse-DNS style; translated Seanime extensions get `seanime.<seanime-id>`.
- `version` is semver and compared as semver: updates only move forward unless the user asks
  for a downgrade. Seanime treats any differing version string as an update.
- `api` is the Akaru extension API version; the host refuses majors it does not support and runs
  older minors through adapters.
- The Extensions page validates `text`, `secret`, `switch`, `select`, `number` and `url`
  preferences from an installed manifest. Each profile has its own enabled state and values.
  `SecretStore` holds secret preferences. The provider receives its effective preferences
  when Akaru calls `getSettings`.

**Package**: a `.satx` file (zip) with the manifest, `main.js` or `component.wasm`, optional
assets and the licence, plus a detached minisign signature. Integrity is the SHA-256 of the
package.

## 3.3 Runtimes

**JavaScript: Boa.** Boa is a pure-Rust engine and an interpreter, so it is allowed on iOS and
tvOS where JIT is not. It covers the ES2015+ features the census shows (classes, async/await,
arrow functions, template literals, `Set`, `Map`, `Object.entries`, `eval`).

- TypeScript is transpiled with `oxc` (parse, strip types, lower to the supported target) when an
  extension is installed, on device; there is no runtime transpilation.
- Each extension gets its own isolate thread (Boa contexts are not `Send`) with a job queue.
  Providers get a pool of two isolates by default. A host-implemented job executor drives
  promises from the core's async `fetch`, instead of Seanime's 10 ms polling loop.
- Limits: a deadline per call (60 s for provider methods, which chain several requests of up to
  35 s each; 5 s for hook interceptors; set per kind), Boa's runtime limits on loop iterations, recursion and stack, result size caps, and
  isolate recycling after a call budget. A runaway script costs one call, not a hung thread.
  Seanime has no execution timeout on provider calls.
- On Android Boa stores its values as an enum (`jsvalue-enum`). A 64-bit Arm phone marks memory
  addresses in their top byte, the packed values Boa uses elsewhere have no room for that, and the
  isolate ends with a panic. An Arm emulator shows it, an Intel one doesn't.
- Hooks and UI callbacks are real closures held by the isolate. Seanime serializes callbacks to
  source text and recompiles them, which loses closures.
- Every call returns a trace next to its result: the console lines and each request the
  extension made (method, URL, status or failure, and whether the answer was a bot-protection
  challenge). The marketplace pipeline and the developer tools read failures from it.

**Boa gaps and their workarounds.** Boa 0.22 (the current release) has four gaps that real
marketplace providers hit. All are handled when the source is prepared (`akaru-ext-seanime`
`source`) or in the web prelude, so extensions run unmodified:

| Gap | Effect in Boa | Workaround |
|---|---|---|
| `this` inside an arrow nested in another arrow that does not itself use `this` | Resolves to the wrong object ("not a callable function"): Boa marks the outer arrow's scope instead of the method's when the inner arrow escapes `this` | An oxc pass adds a direct `this` reference to each such outer arrow, which makes Boa capture the method's `this` |
| `using` as an identifier | Parse error outside its declaration (explicit resource management keyword) | Renamed to a fresh identifier; shorthand properties keep their key |
| `Date` parsing | Only strict ISO 8601; RFC 2822 with numeric offsets, `YYYY-MM-DD HH:MM:SS`, slashed and month-name dates give `Invalid Date` | The prelude wraps `Date` and `Date.parse` with a lenient fallback that runs only when Boa's parser fails |
| Empty `export {}` left by oxc after type-only exports | Parse error in a script | Removed after the TypeScript transform |

JavaScript payloads are rewritten only when one of these passes changes something; otherwise
Boa runs the upstream text byte for byte. oxc's own arrow-function lowering is not used: it
mishandles class fields, `super`, `arguments` and `new.target` inside arrows.

**WebAssembly: Wasmtime components.** For authors who want Rust, Go (TinyGo), or compiled JS, and
for performance-sensitive extensions. WIT worlds per kind (`akaru:provider/anime-torrent@1.0.0`
and so on) import host interfaces (`akaru:host/http`, `html`, `kv`, `log`, `config`). Cranelift
compiles ahead of time on desktop and Android; the Pulley interpreter runs on iOS and tvOS. Fuel or
epoch interruption and `StoreLimits` memory caps enforce budgets.

**Process isolation** is not required for 3.0 because both engines are memory-safe sandboxes
inside a Rust host, but the host API is message-based so an out-of-process extension host on
desktop remains an option.

## 3.4 Host API and the Seanime compatibility layer

Native Akaru extensions see a typed, namespaced API (`akaru.http`, `akaru.html`, `akaru.crypto`,
`akaru.kv`, `akaru.config`, `akaru.log`, `akaru.parse`, `akaru.match`, `akaru.anilist`,
`akaru.catalog`, `akaru.player`, `akaru.ui`), with TypeScript typings generated from the Rust
definitions so they cannot drift (in Seanime, `core.d.ts` declares `$unmarshalJSON` and
`__isOffline__` while the runtime binds `$unmarshal` and `$isOffline()`).

Translated extensions run in **compat mode**: the Seanime globals are installed as shims over the
same native implementations.

| Seanime API | Akaru implementation | Status |
|---|---|---|
| `fetch(url, opts)` | `HttpStack` with the SSRF guard, per-extension cookie jar and rate limit. `text()` and `json()` return values synchronously, as in Seanime, which also satisfies `await`. `noCloudflareBypass` is accepted. TLS verification is always on (Seanime turns it off) | Shim |
| `LoadDoc`, `Doc` | `scraper` (html5ever and CSS selectors) behind a selection object with the full method list: `find`, `children`, `each`, `map`, `filter`, `not`, `is`, `has`, `eq`, `first`, `last`, `parent(s)`, `closest`, `next/prev(All/Until)`, `siblings`, `attr(s)`, `data`, `text`, `html`, `contents`, `end` | Shim |
| `CryptoJS.AES`, `CryptoJS.enc.*` | RustCrypto AES-CBC with PKCS7 and EVP_BytesToKey, reproducing Seanime's actual output format (IV and ciphertext in Base64) and its key hashing rule | Shim |
| `$store` | Per-extension in-memory store with `watch` | Native |
| `$storage` | `ext_kv` namespace with a quota | Native |
| `$database` | Typed facade: local files (read), AniList token (only with `anilist-token`), auto-downloader rules and items, fillers | Partial |
| `$anilist` | Scoped AniList client facade, including `customQuery` | Native |
| `$habari.parse` | `akaru-parse`, with results mapped to habari's field names | Shim |
| `$scannerUtils.*` | `akaru-library` normalization and matching helpers | Shim |
| `$torrentUtils.getMagnetLinkFromTorrentData` | Pure-Rust bencode parse to a magnet link | Shim |
| `$goFeed.parse` | `feed-rs` | Shim |
| `$getUserPreference`, `{{field}}` | Typed config; `{{field}}` substitution at load time in compat mode only | Shim |
| `Buffer`, `atob`, `btoa`, `TextEncoder`, `TextDecoder`, `URL`, `URLSearchParams`, `FormData`, `setTimeout`, `setInterval` | Native polyfills | Shim |
| `$sleep` | Suspends the call without blocking other isolates | Shim |
| `console.*` | `tracing`, shown in the extension's log panel | Native |
| `ChromeDP` | Opt-in on desktop: CDP over `chromiumoxide` against a user-installed Chromium (decision D9) | Partial |
| `$os`, `$filepath`, `$io`, `$bufio`, `$mime` | Desktop only, checked against declared read and write paths and command scopes | Partial |
| `$shared.define` / `use` | Real shared modules inside the extension | Native |
| `$app.getVersion` and similar | Reports a configured Seanime-compatible version and the Akaru version separately | Shim |
| `$ui.register(ctx)` | See 3.5 | Partial |
| `ctx.dom.*`, `newWebview` | Calls succeed as no-ops and are logged; the plugin is labelled partial or unsupported | Unsupported |

**Compatibility levels** shown in the store and the index:

- **Native**: written for Akaru.
- **Compatible**: Seanime extension whose census shows only supported APIs; passes conformance.
- **Partial**: runs, with named features missing (for example DOM styling or a webview tab).
- **Requires browser**: needs the opt-in headless browser.
- **Unsupported**: depends on DOM or webviews for its core function.

## 3.5 Plugins: hooks and native UI

### 3.5.1 Hook bus

`akaru-plugins` exposes core `DomainEvent`s and interception points as hooks. Observers run
asynchronously and cannot block the app. Interceptors (hooks allowed to modify data, such as an
AniList collection before display) run in priority order within a deadline and fail open: a slow or
failing plugin is skipped and reported, never awaited indefinitely.

Seanime hook names map onto Akaru hooks; the census sets the order of work.

| Seanime hooks (census rank) | Akaru hook |
|---|---|
| `onPreUpdateEntry`, `onPreUpdateEntryProgress`, `onPreUpdateEntryRepeat`, `onPreDeleteEntry` | `anilist.entry.before_write` (interceptor) |
| `onPostUpdateEntry`, `onPostUpdateEntryProgress`, `onPostUpdateEntryRepeat`, `onPostDeleteEntry` | `anilist.entry.written` |
| `onGetAnimeCollection`, `onGetRawAnimeCollection`, cached variants, manga variants | `anilist.collection.loaded` (interceptor) |
| `onAnimeScheduleItems`, `onUpcomingEpisodes` | `schedule.loaded` (interceptor) |
| `onDiscordPresence…Requested`, `onDiscordPresenceClientClosed` | `discord.presence.building`, `discord.closed` |
| `onAnimeLibraryStreamCollection`, `onAnimeEntry`, `onAnimeMetadata(Requested)` | `title.loaded`, `metadata.loaded` |
| Scanner, auto-downloader, torrent search, debrid, playback families | `library.scan.*`, `autodl.*`, `stream.*`, `player.*` |

Seanime's `e.next()` and `e.preventDefault()` semantics are emulated in compat mode. A hook with no
Akaru equivalent registers successfully, never fires, and appears in the plugin's compatibility
report.

### 3.5.2 Native UI from a declarative tree

Seanime's tray, modal and command palette content is already a declarative component tree
(`stack`, `flex`, `text`, `button`, `input`, `select`, `checkbox`, `radioGroup`, `switch`, `tabs`,
`badge`, `img`, `alert`, `tooltip`, `dropdownMenu` and more). Akaru renders the same tree natively.

```rust
pub enum UiNode {
    Stack { axis: Axis, gap: Spacing, children: Vec<UiNode> },
    Text { text: String, style: TextStyle },
    Button { label: String, intent: Intent, on_press: HandlerId, disabled: bool },
    TextField { field: FieldRef, label: String, placeholder: Option<String> },
    Select { field: FieldRef, options: Vec<Choice> },
    Toggle { field: FieldRef, label: String },
    RadioGroup { field: FieldRef, options: Vec<Choice> },
    Tabs { tabs: Vec<TabNode> },
    Badge { text: String, intent: Intent },
    Image { source: ImageSource, size: ImageSize },
    Alert { title: String, body: String, intent: Intent },
    Link { label: String, route: Route },
    Menu { label: String, items: Vec<MenuItem> },
    Divider,
}
```

- SwiftUI renders it with a recursive view; Slint renders a flattened tree through generic
  components (Seanime trays are shallow), with `slint-interpreter` as a fallback for unusually
  deep trees.
- Styling is limited to design tokens and intents. Arbitrary CSS (`css` nodes, style props) is
  ignored, which keeps plugins visually consistent with the native app.
- Updates are diffed in the core, so a plugin re-rendering its tray sends only changes.

**Surfaces**

| Seanime surface | Akaru surface |
|---|---|
| Tray (`newTray`) | Extensions button in the toolbar opening a native popover (macOS, iPad), sheet (iPhone), or panel (Slint) |
| Anime/manga page buttons and dropdown items | Title page action bar and its overflow menu |
| Media card and episode context menu items | Native context menus |
| Command palette | A Spotlight provider with its own section |
| Toasts | Native toasts and, when backgrounded, notifications |
| Modal, form | Native sheet with the form rendered from the tree |
| `screen.navigateTo("/entry?id=")` and similar | Typed `Route`s for known Seanime paths; unknown paths are ignored |
| `ctx.state`, `effect`, `computed`, timers, `fieldRef`, `eventHandler` | Implemented natively in the plugin host |
| Webview slots, DOM | Unsupported |

## 3.6 Permissions and consent

- **Declared, never implied.** Scopes mirror Seanime's (`storage`, `database`, `playback`,
  `debrid`, `anilist`, `anilist-token`, `custom-client`, `system`, `cron`, `notification`,
  `discord`, `torrent-client`, `auth`, `extensions`, `settings`) plus Akaru's (`network.local`,
  `library.read`, `library.write`, `player.control`, `ui.surfaces`, `browser`).
- **Network.** Plugins must declare domains with a reason. Providers may reach any public host,
  because scrapers follow video CDNs discovered at runtime, but never private or loopback
  addresses without `network.local`, and never with another extension's cookies.
- **Consent screen** before install, update and re-enable. The stored installation includes the
  approved permissions and the SHA-256 of the downloaded payload. The update dialog shows added
  and removed domains and scopes. Approval applies to the downloaded payload and the version that
  was installed when the dialog opened.
- **Sensitive scopes** (`anilist-token`, `system`, `browser`, `network.local`, `auth`,
  `settings`, `extensions`) are highlighted. Every update requires approval, including each item
  in **Update all**.
- **Provider runtime.** The installed JavaScript and TypeScript providers run with the existing
  Seanime compatibility layer. Its network client permits public addresses and isolates cookies
  for each loaded provider. The consent dialog shows declared permissions and known domains.

## 3.7 Marketplace client

**Repository formats accepted**

1. **Akaru index.** The app includes the default index from `marketplace/index/v1/index.json`.
   A remote index requires a detached `.minisig` signature and the repository's Ed25519 minisign
   public key entered in Base64 when adding it. For both indexes, reviewing a provider retrieves
   the script from `upstream.payloadUri` or, when that field is empty, the inline `payload` from
   the Seanime manifest at `upstream.manifestUri`. The manifest must match the indexed upstream
   ID, version, provider kind and language. The SHA-256 pin covers the exact decoded script, not
   the JSON wrapper. A manifest cannot replace the indexed permissions or redirect the client to
   a second script URL. Browsing the index alone never fetches a provider script.
2. **Seanime marketplace arrays** such as `Main.json` and Seanime's own `marketplace.json`: a bare
   array of manifest objects. Parsing is lenient (mixed-case `lang`, empty `payloadURI` resolved
   through `manifestURI`, community fields kept). Inline scripts get compatibility labels when
   the index loads. When the user requests consent, Akaru reads the linked manifest for missing
   preferences and analyses the payload.
3. **A single manifest URL.** Seanime uses JSON. Akaru accepts TOML or JSON with a pinned payload
   and resolves relative entry paths against the manifest URL.

**Trust levels**

| Level | Source | Behaviour |
|---|---|---|
| Bundled | Default index shipped with Akaru | Payloads must match the hashes in the bundled index |
| Trusted repository | Remote Akaru index verified with the key entered for that repository | Payloads must match the hashes in the signed index |
| Unverified | Seanime arrays, standalone manifests and local novel packages | The consent dialog identifies the trust level. The app records the downloaded payload hash |

The client uses ETags for conditional refreshes of configured URLs. Updates require a newer
semantic version from the repository that supplied the installation. Broken and deprecated entries
are hidden in the marketplace. The Installed tab flags matching installations. Removing a
repository stops update checks for its installations. Repository URL queries live in
`SecretStore` and are hidden from the configured repository list.

The Slint page provides search, kind filters, compatibility and trust badges, author links, a
detail drawer, and repository management. JavaScript and TypeScript torrent, streaming, manga, novel and
catalog providers are installable. Data-only palettes can be installed from supported manifests.
The catalog can display additional kinds with their compatibility status.

## 3.8 The default Akaru marketplace and its translation pipeline

### 3.8.1 Repository

Akaru builds the default marketplace from the translation pipeline's checked-in index. Its
payload hashes bind the bundled entries to their translated upstream versions. A separately
published marketplace uses the same index format with a detached signature.

```text
sources.toml                 upstream marketplaces and individual manifests to follow
policy.md                    inclusion policy and takedown process
curation/<id>.toml           human decisions: compat override, notes, block, aliases, allowed sensitive scopes
shims/<id>.js                optional small adapters, only where the upstream licence allows
fixtures/<kind>/…            recorded HTTP sessions for conformance tests
index/v1/index.json          generated
index/v1/index.json.minisig  generated
reports/<id>.md              generated compatibility report per extension
reports/census.json          generated API census
.github/workflows/sync.yml   scheduled pipeline
```

The pipeline code lives in the Akaru repository (`tools/akaru-market-translate`) and reuses
`akaru-ext-seanime`, so the CI translation and the on-device import of third-party arrays share one
implementation.

### 3.8.2 Pipeline

```text
sync ─▶ fetch ─▶ analyze ─▶ transpile ─▶ classify ─▶ verify ─▶ package ─▶ index + sign ─▶ pull request ─▶ publish
```

1. **sync**: read `sources.toml`, fetch each upstream list with conditional requests, normalize
   entries (IDs, `lang` case, empty `payloadURI`).
2. **fetch**: download manifests and payloads with size caps and timeouts; record SHA-256; fetch
   the upstream repository's licence through the hosting provider's API.
3. **analyze**: parse with `oxc` into an AST; record the kind, the provider class and its
   methods, every Seanime global and `ctx` member used, hooks registered, `{{field}}` placeholders,
   string-literal domains, ES features, `eval` use, and sensitive APIs. Aggregate into the census.
4. **transpile**: TypeScript to JavaScript for the Boa target, with source maps.
5. **classify**: assign the compatibility level from the analysis and the curation file.
6. **verify**: run each provider in a headless Akaru runtime (call `getSettings`, check the
   methods its kind needs, search a fixed query, validate result schemas). The live search's
   request trace decides the outcome: results, empty, bot challenge, unreachable, HTTP error or
   failure. Only the last four exclude an entry, and every run re-checks, so a site that comes
   back returns to the index. `marketplace/policy.md` holds the exact rules. Plugins are loaded,
   their UI trees rendered headlessly, and their hooks registered.

   Two facts about the upstream marketplace shape this step. The listing does not carry each
   extension's `userConfig`, so the pipeline reads the manifest at `manifestURI`, as Seanime's
   installer does, before substituting `{{field}}` placeholders. And Seanime calls some methods
   only when they exist (a torrent provider's `getTorrentInfoHash` and `getTorrentMagnetLink`), so
   only the methods Seanime always calls are required.
7. **package**: write the Akaru manifest (with synthesized network domains from the analysis,
   permissions from the Seanime manifest, `compat.seanime` provenance) and, in hosted mode, the
   `.satx`.
8. **index and sign**: write `index.json` with per-entry upstream reference, pinned hashes,
   compatibility level, permissions, upstream status tags and scan counts, verification result and
   time; sign with a key held in CI secrets; publish a signed key list to allow rotation.
9. **pull request**: the scheduled job (every six hours) opens or updates one PR. New extensions,
   new permissions, new domains, new sensitive APIs and compatibility downgrades are highlighted
   for human review; nothing merges without a maintainer.
10. **Publish the index.** Clients fetch configured remote indexes with conditional requests. The bundled
    index is distributed with the app.

### 3.8.3 Licensing and attribution (decision D7)

- **Reference mode (default)**: the index pins the upstream payload URL and its SHA-256; the
  client downloads from upstream, verifies the hash and transpiles on device. Akaru never rehosts
  code it has no licence to redistribute.
- **Hosted mode**: used when the upstream licence permits redistribution (or the author
  opts in), for example to ship a fixed version or a shim. Attribution and the licence travel in
  the package.
- Cards show named authors and link to documentation and source code when the index supplies
  their URLs.
- The extension SDK and typings are published under a permissive licence so extension authors are
  not bound by the app's GPL.

### 3.8.4 Policy

`policy.md` states what the default marketplace includes (for example: verified to load, not
flagged by malware scans without review, not deprecated upstream), how compatibility is labelled,
and how authors and rights holders request changes or removal. Akaru itself ships no content
providers; users can add any repository they choose.

## 3.9 Developer experience

- `akaru-ext init --kind onlinestream-provider --lang ts` scaffolds a project with generated
  typings.
- `akaru-ext test` runs methods in the headless runtime against live or recorded HTTP and checks
  result schemas.
- `akaru-ext pack` and `akaru-ext sign` produce a signed `.satx`.
- **Extensions → Install from folder** accepts a [local novel package](#installing-a-local-novel-package).
- `akaru-ext port <seanime-manifest-url>` runs the translation pipeline locally and prints the
  compatibility report, so Seanime authors can see what to change for a native release.

## 3.10 Threat model

| Threat | Mitigation |
|---|---|
| Malicious or compromised payload | Signed index, pinned hashes, consent on every permission change, sandboxed engines, no auto-update for sensitive scopes |
| Exfiltration of user credentials | Secrets only through scoped APIs; AniList token only with `anilist-token` and explicit consent; per-extension cookie jars |
| Attacks on the local network | SSRF guard blocks private ranges without `network.local` |
| Man-in-the-middle on extension traffic | TLS verification always on |
| Runaway or hostile code | Deadlines, iteration limits, fuel, memory caps, isolate recycling |
| Supply-chain drift | Upstream changes enter through a reviewed pull request; hashes pinned; plain HTTP refused for manifests and payloads |
| Data loss through plugins | Write scopes explicit; `$database` facade exposes no raw store access |
