# Part 2: Core subsystems

[Back to the blueprint index](README.md)

- [2.1 Catalog and identity](#21-catalog-and-identity)
- [2.2 AniList](#22-anilist)
- [2.3 Other trackers](#23-other-trackers)
- [2.4 Metadata pipeline](#24-metadata-pipeline)
- [2.5 Library management](#25-library-management)
- [2.6 Streaming](#26-streaming)
- [2.7 Auto-downloader](#27-auto-downloader)
- [2.8 Media servers](#28-media-servers)
- [2.9 Downloads and offline](#29-downloads-and-offline)
- [2.10 Social and remote](#210-social-and-remote)
- [2.11 Music, live TV, Seerr, Discord, manga](#211-music-live-tv-seerr-discord-manga)
- [2.12 MPV integration](#212-mpv-integration)

## 2.1 Catalog and identity

Akaru has one catalog graph that every source feeds. This is what makes "one title, every
source" and unified library browsing possible.

```rust
pub enum TitleKey {
    AniList(AniListId),
    Tmdb(TmdbKey),
    Server { server: ServerId, item: ServerItemId },
    Custom { source: ExtensionId, item: CustomItemId },
}

pub struct Title {
    pub key: TitleKey,
    pub links: IdLinks,
    pub kind: TitleKind,
    pub titles: TitleNames,
    pub artwork: ArtworkSet,
    pub episodes: EpisodeLayout,
}

pub struct IdLinks {
    pub anilist: Option<AniListId>,
    pub mal: Option<MalId>,
    pub anidb: Option<AniDbId>,
    pub tvdb: Option<TvdbId>,
    pub tmdb: Option<TmdbKey>,
    pub imdb: Option<ImdbId>,
}

pub enum EpisodeRef {
    Main { number: u32 },
    Special { code: SpecialCode },
    Creditless { kind: CreditlessKind, index: u32 },
    Movie,
}

pub enum Availability {
    LocalFile(LocalFileId),
    ServerItem { server: ServerId, item: ServerItemId, version: Option<VersionId> },
    DebridCached { provider: DebridProvider, item: DebridItemRef },
    TorrentCandidate(TorrentCandidateId),
    Online { provider: ExtensionId, episode: OnlineEpisodeRef },
    Peer { device: LinkDeviceId, file: PeerFileRef },
}
```

**Typed identity everywhere.** Satra 2 passes `"$serverId:$itemId"` strings, scope strings and a
raw `MediaItem.raw` map, and `MediaBackend.fromString` silently maps unknown values to Plex
(`lib/media/media_backend.dart:34-41`). Akaru uses newtypes for every ID and fails on unknown
discriminants.

`akaru-types` serializes fieldless discriminants as stable strings and payload-bearing enums
as a string tag followed by a typed payload. Identifier newtypes retain their scalar encoding.
`LanguageCode` parses BCP 47 tags. `Timestamp` uses signed Unix milliseconds, and
`MediaDuration` uses unsigned milliseconds.

**ID mapping service** (`akaru-ids`). One service answers "which AniList entry and episode is this
TVDB season 2 episode 5?" and the reverse. It is the foundation for tracker scrobbling from Plex
and Jellyfin, for linking server anime to AniList, and for library matching.

- `akaru-ids-build` joins anime-offline-database, Anime-Lists XML and Fribb cross-ID data. It
  merges rows by AniDB and other title-level IDs, preserves separate entries that share a
  series ID, and emits canonical order. The index covers AniList, MyAnimeList, AniDB, TVDB, TMDB,
  IMDb, Kitsu, Anime-Planet, Anime News Network, aniSearch, LiveChart, Simkl, AnimeCountdown and
  Notify. TMDB TV and movie IDs have distinct namespaces.
- For a signed-in AniList account, online server playback can also resolve an episode when the
  configured index and server have no AniList target. It asks ani.zip for the public TVDB series
  ID and verifies the TVDB episode ID (or the exact series, season, and episode when no episode ID
  is supplied). If a server combines cours, it follows a unique TV sequel/prequel and verifies
  that part against the same TVDB show. Unknown, contradictory or ambiguous mappings leave
  AniList untouched; playback and its local resume key are independent of this lookup.
- The payload is ASCII `AKARUIDS`, a little-endian 16-bit format version (currently 1) and a
  postcard dataset. The detached `.minisig` uses prehashed Ed25519. The tool reads an unencrypted
  minisign signing key via `--key PATH` and writes the payload to `--output PATH`. Use
  `--sources-dir PATH` to build from local `offline.json`, `anime-list.xml` and `fribb.json`.
  Equal input produces equal payload bytes. Minisign randomizes each signature.
- `DatasetCache` takes a signed snapshot and a trusted public key. It gives the caller the last
  verified ETag for a conditional fetch at most once per 24 hours and retains the last verified
  index after a failed update. Release integration supplies the bundled payload, key and fetch
  transport. The offline database identifies its licence as ODbL 1.0 plus DbCL 1.0. Confirm the
  terms for Anime-Lists and Fribb before distributing a combined release snapshot.
- Episode resolution tries TVDB and then TMDB. Explicit episode pairs take precedence over
  ranges, Anime-Lists season defaults and Fribb offsets. Equal-priority disagreements within
  one catalog leave that coordinate ambiguous. Reverse lookups check the forward mapping before
  returning coordinates. HAMA's episode AniDB ID is used only in season 1. A season-specific
  entry does not absorb an unmapped season, and mapped AniDB specials carry no list progress.
  This follows the Satra 2 resolution policy in `lib/services/trackers/tracker_id_resolver.dart`.

**As built.** The app facade resolves server items to AniList through their external IDs or the
`akaru-ids` index, falls back to TMDB when available, and retains server identity for unlinked
items. A server's search and its Home rows may leave the external IDs out: `MediaProfile::remember`
then keeps the known ones, or the title would change its identity. A `Card` carries `server_copy`,
the server entry it came from; its artwork paths and Play use that entry and need no second lookup.
`library` combines known server titles with matched local files. `catalog_title` also
looks up linked server items and combines the local and server copies on each episode.
`episode_copies` ranks device files, LAN servers, then remote servers. `episode_versions`
expands server copies with available versions. A profile's `SourcePin` gives a device or server
priority for that title. `prepare_catalog_playback` takes an explicit copy or tries the ranked
copies in order, and builds a `file://` URL from the canonical path for a device file.

## 2.2 AniList

`akaru-anilist::AniList` owns one Akaru profile's account binding, collection snapshots and list
operation log. The facade supplies a `ProfileId`, a shared `Store` and the platform's
`SecretStore`. The catalog uses `akaru-types::AniListId`; the facade resolves server episodes
through `akaru-ids` before passing the resulting progress number to AniList.

**Authentication.** Akaru ships two registered AniList clients, so signing in never asks for a
client ID. The facade's `TrackingSettings` keeps optional overrides that fall back to them.
- The main client's redirect is the loopback URL `http://127.0.0.1:43230/anilist`
  (`LOOPBACK_URL`).
  - `implicit_grant()` binds a one-time OAuth state to a ten-minute deadline.
  - On the desktop, `akaru-slint` listens on that port only while a sign-in is pending and opens
    the authorize URL in the browser.
  - The page it serves reads the fragment, removes it from the address bar, and posts it back to
    `/anilist/token`. The listener checks the `Host` and `Origin` headers and caps the body size.
  - `finish_implicit(&grant, callback)` borrows the grant. A callback from another origin, with a
    different state, or with a malformed fragment (`AuthError::is_foreign_callback`) is rejected
    without ending the attempt. A matching callback, successful or not, ends it.
  - If the port is taken or the browser cannot open, the app falls back to the token flow.
- The PIN client's redirect is AniList's `https://anilist.co/api/v2/oauth/pin`. `pin_url`
  opens it, AniList shows the token, and `sign_in_with_pin` accepts the pasted token. This is the
  "Use a token" path, matching Seanime's login modal.

Both flows verify the token with `Viewer` before storing it in `SecretStore`, and respect its
expiry. Expiry and revocation surface as `AuthState::NeedsSignIn`, with the account scope still
available for offline reads and writes.
[Implicit grant](https://docs.anilist.co/guide/auth/implicit) · [PIN registration](https://docs.anilist.co/guide/auth/)

**GraphQL.** Cynic checks selections, arguments, enums and input types at compile time against
the vendored public AniList introspection schema. All requests use `akaru-net`. The client
covers anime and manga collections, collection relations, base and full title details, filtered
browse and seasonal charts, paged airing schedules, viewer and studio details, viewer statistics,
favourites, and list save, progress, repeat and delete operations. Title details include relations,
trailers, media links, characters, staff, studios, recommendations and score distributions.
The list editor uses raw scores from 0 to 100 and exposes the viewer's score format. Advanced
score edits are named locally and ordered using the viewer's category settings before sending
the mutation. The airing calendar accepts the caller's media IDs. `batch_media` builds up to
20 aliased selections from the checked base query. A batch that AniList nulls because an ID is
missing is split until its valid results can be recovered in input order.

**Rate limits.** A process-wide governor bucket admits 80 requests per minute with a burst of
four. HTTP 429 or zero remaining quota blocks all new requests against the endpoint.
`Retry-After` takes precedence over `X-RateLimit-Reset`; absolute values use the response
`Date` as their reference, with a 60-second default when headers give no delay. Subscribers
get one typed `NetworkEvent::RateLimited` per active block and can read the current deadline
with `rate_limit_until`.

**Collections.** `anilist_entries` holds normalized entries and AniList's per-entry
`updatedAt`. Collection metadata carries the refresh time and whether acknowledged writes
need revalidation. `snapshot` reads immediately and projects any pending edits onto the
confirmed snapshot. After rendering, the facade can call `refresh_if_due` on launch, every
10 minutes while active, on foregrounding, and following a replay that wrote to AniList.
A complete collection fetch replaces the base snapshot atomically after all chunks arrive.
Custom-list duplicates are merged. `refresh_with_relations` returns the relation edges with the
refreshed snapshot for catalog hydration.

**Outage and replay.** List edits and playback changes stage atomically in `anilist_operations`
with `occurred_at`, ordered by occurrence then operation sequence. A replay fetches each live
entry before writing. It discards conflicts with newer or ambiguous same-second timestamps
and reconciles the snapshot with the live entry. An earlier acknowledged write can advance the
same queue when the live entry still matches its receipt. Playback decisions are recomputed
from the live entry to preserve monotonic progress and rewatch rules. Success stores the
authoritative mutation response and acknowledges the operation in the same transaction. The
API has no conditional update for the interval between a version read and its mutation.
The process marks AniList down after four connectivity or server failures within 30 seconds.
The facade calls `maintain` while active and after staging changes, using the reported probe and
replay deadlines. Due probes run at 10-second intervals. Queue retries back off from 15 seconds
to a maximum of five minutes. Favourite toggles are immediate online operations.

**Progress rules.** A `PlaybackSession` evaluates the configured threshold, 80 percent by
default, at progress and stop callbacks. A durable write satisfies the session once. Akaru clamps
progress to the known total, promotes PLANNING to CURRENT, and fills missing UTC start and
completion dates. REPEATING stays active until completion, which increments the repeat counter.
A COMPLETED entry prompts for rewatch confirmation or starts one automatically, according to
the setting. Unwatching lowers progress for an in-progress entry and preserves the list record.
An unwatch of a completed or absent entry leaves the list as it was.

**Local lists.** `ListScope::Local` works without an AniList account and shares the same entry
model and progress rules for anime and manga. `stage_local_push` queues local entries for
creation after sign-in. An existing account entry wins a conflict. Local entries remain
available under the profile's local scope.

**As built in the app facade.** `App::tracking` returns the active profile's `TrackingProfile`.
It exposes both sign-in flows and provides cached, diff-backed list views through
`anilist_list` for each scope and media kind. The stored client-ID overrides are empty by
default. The browser and token-page links require the corresponding registration. Builds with
empty registration constants use the profile overrides for those links. List edits, deletes,
local uploads and tracked playback stage changes durably
and publish the optimistic list view immediately. A profile-scoped worker wakes on sign-in,
list access or a staged change, then calls `maintain` and refreshes the anime and manga
snapshots when due. It uses a ten-minute idle interval and schedules earlier runs for replay
or outage probes. Both server playback and scanned local copies use the same progress rules
and the same profile setting for rewatch confirmation.

### Release calendar

`akaru-calendar` defines a common release entry and time-range source interface. Each
entry carries the title identity, episode number, air time, release kind, source, artwork,
and premiere, finale and delay flags. `akaru-app` combines sources for the active profile's
AniList Watching and Planning lists and library titles already matched to AniList. Matching
from the library also works while signed out.

- **Subbed releases** come from AniList's paginated airing schedule.
- **Dubbed releases** come from the same feeds as Seanime's Dub Schedule extension. The
  [upcoming dub schedule](https://raw.githubusercontent.com/RockinChaos/AniSchedule/refs/heads/master/raw/v2/dub-schedule.json)
  supplies new air times and delay flags. The
  [released episode feed](https://raw.githubusercontent.com/RockinChaos/AniSchedule/refs/heads/master/raw/dub-episode-feed.json)
  takes precedence when both feeds carry the same AniList ID and episode number. A delayed
  episode appears at its revised time. Indefinite delays have no calendar date.

The facade reads from the versioned store first and refreshes in the background. The dub
feeds use `akaru-net` and revalidate at most every three hours with ETag and Last-Modified
when provided. Recent AniList time windows are cached per profile. Cached releases remain
available offline.

**All anime** reads AniList week by week (`catalog/schedule.rs`). AniList counts every page of a
request against its limit of 30 a minute, so a week asks for two pages and goes on only while
the last page is full. A week saved after it ended is final and is not asked for again for 30
days; other weeks are refreshed after six hours. When the limit is reached, the weeks already
loaded stay on screen and the rest follow by themselves once AniList answers again.

**Popular** uses the public [Cinemeta](https://v3-cinemeta.strem.io/) catalogs only when
requested. The app asks `v3-cinemeta.strem.io` for the top series and movies for the
selected year, including the following year in December. For future dates it also checks
the all-time movie catalog. Requests redirect to `cinemeta-catalogs.strem.io`. Posters,
backdrops and stills come from `images.metahub.space`, `live.metahub.space` and
`episodes.metahub.space`. Cinemeta supplies IMDb identifiers and ratings. Requests need
no account or key and send no library or viewing history.

The calendar ranks titles with dates in the requested range by Cinemeta popularity,
keeping up to 30 shows and 12 movies. Episodes in the same season on the same UTC day
share one release. Movie dates have no clock time. Japanese animation, news, talk shows
and season zero are excluded. Each catalog is checked at most once every six hours,
even on manual refresh. Only the fields needed for releases are saved. A failed
request leaves saved releases available and delays the next attempt for ten minutes.

Each profile defaults to **Show both**, with separate SUB and DUB entries. **Prefer sub**
keeps subbed releases for a title if that title has any subbed releases in the loaded
schedule, and otherwise shows its dubs. **Prefer dub** applies the same rule with the
languages reversed. **Sub only** and **Dub only** each show one release kind. Preference
changes apply to the loaded calendar and upcoming list immediately.

## 2.3 Other trackers

`akaru-trackers` implements `SeriesProgressTracker` through `MalTracker` and
`EpisodeHistoryTracker` and `RealtimeScrobbleTracker` through `HistoryTracker` for Trakt,
Simkl and MDBList. The facade builds a `TrackerClient` per account binding with `ClientConfig`,
a `ScopedClient` and a `SecretStore`. The client IDs and Trakt relay URL default to empty.
The facade supplies a stable binding ID within each profile and owns playback and history
preferences, including Trakt's independent switches.

- `TrackerClient` stores tokens through `akaru-secrets`. It shares a single in-flight refresh
  per binding, refreshes five minutes before expiry, and retries an authenticated request once
  after a 401. A 429 returns `RateLimited { retry_after }` with the server's delay when provided.
- `TrackerQueue` stores ordered rows in `tracker_queue`. It coalesces repeated history intents
  and retains the greatest pending MAL progress claim within a watch run. FIFO replay batches
  adjacent history rows of the same direction. Watch timestamps survive a restart and are
  sent as `watched_at` on history adds. MAL stores an absolute list counter. The
  `tracker_queue_service` table records backoff separately for each profile, account and
  service. The facade calls `replay_history` or `replay_progress` after enqueueing, on
  reconnect and at the returned retry time.
- MAL starts authorization on the device with PKCE `plain` and validates the callback state.
  `pull_list` and `list_page` read the account's anime list. `update_list` and
  `remove_from_list` push list changes. Playback progress preserves scores, dates, completed
  entries and rewatch state. A completed rewatch writes the new count as an absolute value.
- Trakt obtains the device code directly. The configured Akaru relay receives JSON POSTs
  with `client_id` and `grant_type`. Device exchange uses `device_code` with `code`.
  Refresh uses `refresh_token` with `refresh_token`, and revocation uses `revoke` with
  `token`. The relay supplies the client secret and forwards Trakt's token responses and
  status codes, including `Retry-After` on throttling. Deployment of the relay is part of
  decision D6.
- Simkl selects the V1 or V2 registration from the access token. New grants use V2 with
  `media:write`. Playback reports serialize through its 20-second lock. Trakt checkpoints a
  seek with pause and start, while MDBList checkpoints through start and keeps trailing
  slashes on its routes. The facade may call `reconcile_watched_after_stop` when playback
  crossed the local watched threshold and needs a history write. Stop reports carry the
  measured progress.

**As built in the app facade.** `TrackingProfile` caches a shared client for each configured
tracker registration. When playback reaches the profile's threshold, it queues mapped MAL
progress or Trakt, Simkl and MDBList history for connected trackers with playback sync enabled.
History replay uses the timestamp captured when playback reached the threshold. Per-service
workers drain the persistent queue after playback and reconnect, and follow its retry time.
`mal_list` exposes the cached account list as a view. `mal_refresh` pulls the remote list and
`mal_edit` and `mal_delete` write to MAL and refresh the view. Queued playback progress also
refreshes the cache after replay. Tracker credentials stay in `SecretStore`.

## 2.4 Metadata pipeline

`akaru-metadata` resolves an `AnimeQuery` with the public ani.zip API and the signed
`akaru-ids` index. The query carries AniList identity, titles, format, counts, relations
and banner. The API returns `AnimeMetadata` with episodes keyed by AniDB code, normalized
counts, external mappings, artwork and markers.

- Ani.zip supplies episode titles, TVDB and TMDB links, air dates and images. Anime-Lists
  coordinates from `akaru-ids` take precedence for the same catalog ID and preserve split-cour
  season and episode placement. The absolute offset is episode `1`'s absolute number minus
  one whenever that number is available.
- When AniList counts one extra episode and AniDB has `S1` or `0`, the model exposes episode
  zero and shifts main progress by one. When AniList counts multiple extras and AniDB has
  both `S1` and `S2`, the model exposes those special slots separately. Main episodes carry
  progress numbers and a movie carries one unit. Specials and creditless openings and
  endings have episode references without progress numbers.
- `ParentMetadata` relates a child entry to a parent's special codes with a numeric offset.
  Borrowing fills missing child episode details and records their source. Titles prefer
  AniDB, with TVDB replacing placeholders. Episode stills fall back to the title banner.
- TMDB accepts an optional user-supplied key. It enriches episode stills and title credits,
  and `TmdbProvider::title` also looks up non-anime movies and shows. AnimeFillerList flags
  are best effort and can use a supplied page slug and episode offset. AniSkip supplies
  opening, ending and recap intervals by MAL ID. The built-in sources use `akaru-net`.
- One `EpisodeMetadataProvider` trait supports episode sources and enrichment sources.
  `MetadataPipeline::add_provider` and `replace_provider` let the facade register built-ins
  and extensions in the relevant stage.
- `MetadataPipeline::load` serves the per-title cache for six hours by default.
  `LoadPolicy::Refresh` fetches on demand, with the last successful snapshot available if a
  required source fails. The facade calls `set_tracked` for the union of titles tracked
  across profiles. The cache and offline snapshot update in the same `akaru-store`
  transaction. `snapshot` and `LoadPolicy::Offline` serve tracked titles from disk without
  a network request.

## 2.5 Library management

This is a re-architecture, not a port: Satra 2 has no local library at all (it browses server
libraries), and Seanime's scanner has known defects (random rule order, an ignore rule that never
matches, a watcher that misses new folders, the whole file list stored as one JSON blob).

### 2.5.1 Concepts

- **Sources**: local roots, media servers, and Akaru Link peers.
- **Libraries** are user-defined views over sources, not mirrors of server sections. "Anime" can
  combine two local folders and a Jellyfin library; "Movies" can combine Plex and Emby.
- **Titles** come from the catalog graph; files and server items attach to titles and episodes.
- **States** per local file: `Active`, `Locked` (a manual decision the scanner never changes),
  `Ignored`, and `Missing { since }` when its root is offline (kept, not deleted).

```rust
pub struct LocalFile {
    pub id: LocalFileId,
    pub root: LibraryRootId,
    pub path: RelativePath,
    pub fingerprint: FileFingerprint,
    pub parsed: ParsedRelease,
    pub assignment: Assignment,
    pub state: FileState,
}

pub enum Assignment {
    Unmatched { reason: UnmatchedReason },
    NeedsReview { candidates: Vec<ScoredCandidate> },
    Matched { title: TitleKey, episodes: EpisodeSpan, provenance: MatchProvenance },
}

pub enum MatchProvenance {
    Automatic { score: MatchScore, breakdown: ScoreBreakdown, rules_version: u32 },
    Hint { source: HintSource },
    Rule { rule: MatchRuleId },
    Manual { decided_at: Timestamp },
}
```

### 2.5.2 Local scan pipeline

```text
Discover ─▶ Diff fingerprints ─▶ Parse ─▶ Candidates ─▶ Score ─▶ Group consensus
   ─▶ Hydrate episodes ─▶ Persist per file ─▶ Events (Match Inbox, views, hooks)
```

1. **Discover.** A parallel walk with the `ignore` crate, honouring `.akaruignore` (and
   `.seaignore` for Seanime users), hidden-file rules and the video extension list.
2. **Diff.** Compare `(path, size, mtime, file id)` against `file_fingerprints`. Only new and
   changed files go further, so a rescan of an unchanged library costs a directory walk.
3. **Parse.** `akaru-parse`, a pure-Rust release-name parser covering what anitomy and Seanime's
   habari extract: title, season, part, episode and ranges, episode title, release group,
   resolution, source, codecs, audio and subtitle languages, version, checksum, year. Folder
   names below the root are parsed too, and a season folder passes its season down. The parser is
   also used to pick files inside batch torrents and to read release names from providers.
4. **Candidates.** The user's AniList collection with relations (prequel, sequel, side story,
   alternative, parent), plus a local index of the anime-offline-database so files match even
   when the title is not on the user's list. A token index makes candidate lookup cheap. TMDB
   candidates for non-anime follow in a later phase.
5. **Score.** Seanime's scoring cascade is the starting point (exact title 15, normalized 14,
   token-perfect 12, subset 10; Sørensen–Dice bands; season ±5/−8, part +3/−5, year +4/+2/−10,
   format ±5; accept at 6.0). Akaru makes it deterministic (rules evaluated in a defined order),
   explainable (the breakdown is stored and shown), and three-tiered: automatic above a high
   threshold, Match Inbox in the uncertain band, unmatched below. Thresholds are tuned against
   the corpus (section 2.5.6).
6. **Group consensus.** Files in one folder with the same parsed title must agree; a confident
   majority resolves stragglers, and conflicts go to review.
7. **Hydrate.** Map parsed numbers to `EpisodeRef`s: specials (SP, OVA, OAD, S00Exx), creditless
   OP and ED, movies, episode 0, multi-episode files (`EpisodeSpan`), and absolute numbering
   across cours by walking the sequel chain with ani.zip offsets. Anything that still does not fit
   becomes a review item instead of a silent special.
8. **Persist** per file, with indexes by title, root and state. No collection-wide blobs.

**Hints beat guessing.** Files that Akaru itself downloads (auto-downloader, torrent stream
downloads, debrid downloads) carry a hint with their known title and episode, recorded in the
store and keyed by fingerprint. Users can drop a `.akaru.toml` file in a folder to pin it to a
title. Existing `.nfo` files (Kodi, Jellyfin) and `.plexmatch` files are read for IDs.

### 2.5.3 Watching for changes

`notify` with a full debouncer watches every root recursively, including folders created after
startup. Network shares that do not deliver events are rescanned by fingerprint diff on a timer
and on reconnect. When the inotify watch limit is reached, the watcher falls back to periodic
diffs for that root and says so in settings.

### 2.5.4 Review, rules and organizing

- **Match Inbox**: uncertain and unmatched files grouped by folder, each with the parsed tokens,
  the top candidates, the score breakdown ("why this match?"), and actions: accept, choose
  another, search AniList, lock, ignore, create a rule.
- **Rules**: an ordered list of path or name patterns mapping to a title and an episode formula
  (Seanime's matching and hydration rules, minus the random ordering).
- **Organize** (optional): rename and move files into a template such as
  `{title}/Season {season}/{title} - S{season:02}E{episode:02} [{group}].{ext}`, always with a
  dry-run preview, a journal that can undo, and BLAKE3 verification when a move crosses devices.

### 2.5.5 Remote libraries

Server libraries are browsed live through their backends with the HTTP cache in front, and their
items flow into the catalog graph through the ID mapping service. Anime on a Jellyfin server links
to its AniList entry, so the title page shows the server copy next to local files and streaming
sources, and progress from either side syncs to AniList. The deduplication Satra 2 does for
Continue Watching across servers (`title_copies.dart`) generalizes to every view.

### 2.5.6 Quality gate

A corpus of real-world names drives `akaru-parse` and the matcher: Seanime's and anitomy's test
data (licences permitting), Satra 2's matching tests, synthetic variants from anime-offline-database
synonyms, and opt-in anonymized folder listings contributed by users. CI tracks precision of
automatic matches (target ≥ 99.5 %) and the share of files needing review, and fails on
regressions.

### 2.5.7 As built

`crates/akaru-library` implements 2.5.1 to 2.5.6 behind one `Library` handle over a
`akaru-store` database, a `CandidateIndex` built from any `CandidateSource` (the AniList
collection and the offline database plug in here; the crate does not depend on
`akaru-anilist`), and an `EpisodeMetadata` implementation for cour offsets (`NoEpisodeMetadata`
until `akaru-metadata` provides one). `Library::with_id_mappings` adds the `akaru-ids` index for
`.nfo` and `.plexmatch` IDs.

- **Scan.** `Library::scan(root, ScanMode)` returns a `ScanReport` (discovered, evaluated,
  updated, unchanged). Files persist one record each with indexes by title, root and state;
  `files_for_title`, `files_for_root`, `files_in_state` and `inbox` read them, and
  `listen` hands each `LibraryEvent` to a callback, `subscribe` to a channel. The facade waits
  for them and passes them on in batches of 50 ms, so a quiet library wakes nothing.
- **Tiers.** Automatic needs a score of at least 14 and a lead of at least 3 over the next
  candidate; scores from 6 up go to review with at most eight candidates; the rest stay
  unmatched. Rule evaluation order is fixed and versioned (`RULES_VERSION`).
- **Priority.** Manual decisions and locks are never re-evaluated. Otherwise the first matching
  `MatchRule` wins, then a download hint keyed by fingerprint, then folder hints (`.akaru.toml`
  pins, `.nfo` and `.plexmatch` IDs), then scoring.
- **Review.** `Library::review` applies accept, choose another, lock, ignore and create-rule
  actions, updating the file record and its indexes together.
- **Organize.** `OrganizeTemplate` previews moves; applying a preview records the source's
  BLAKE3 hash in an `OrganizeJournal` before touching files, rejects stale previews and
  existing targets, hard-links within a device and falls back to a verified staged copy across
  devices, and can undo the same record.
- **Watch.** `RootWatch` uses `notify` with a full debouncer and picks up folders created after
  startup; shares without events and roots past the inotify limit fall back to fingerprint
  polling, reported as `WatchMode::Polling { reason }`.

**As built in the facade.** `add_library_root` records a folder for the active profile, runs
an initial incremental scan, and starts a watcher. When the local library activates a profile,
it restores its enabled roots, scans for changes made while it was closed, and restarts the
watchers.
`library_scan_progress` and `library_events` publish changes through profile-scoped views.
`match_inbox` groups review, ignored, and hidden files by folder and includes the profile's
recent scan summaries. `review_match` persists accepts, corrections, ignores, and locks in the
library and stores hidden status with the profile. A lock keeps the match through a scan, and
unhiding returns a file to its current review or catalog state.

The disk-backed facade test with 10,000 synthetic files takes 2.466 s to add the root and run
its first scan, and 68 ms for an unchanged rescan. The rescan reuses all 10,000 matches.

**Measured on Linux** (Ryzen 7 9800X3D, release build, disk-backed redb): a synthetic tree of
10,000 files scans in 290 ms the first time and 17 ms unchanged (median of five rescans). The
corpus in `tests/fixtures/corpus.tsv` has 750 labeled names from Seanime's and habari's test
data plus synthetic series: automatic precision 100 % (567 of 567) with 98.3 % recall, review
precision 94 %, unmatched precision 93.9 %. The corpus test fails below 99.5 % automatic
precision. Automatic misses are films with years and long subtitles and titles whose sequel
shares a prefix; they land in review, not in a wrong match.

## 2.6 Streaming

### 2.6.1 Source resolution

The streaming facade lives in `akaru-app::streaming`. It accepts an AniList title and episode,
with the catalogue's aliases, release year, external IDs and episode numbering when available.
Online and torrent searches fan out across enabled providers of the matching extension kind.
Local and server copies remain the default when present. A title can remember a specific
streaming source. For titles without library copies, automatic playback tries cached debrid,
a seeded torrent, then an online stream. Disabling torrent auto-selection leaves release
selection to the viewer.

After 160 ms of episode focus, the title warms that episode's provider results. The player
prepares the next episode at 80% using the current source and the regular binge countdown.

### 2.6.2 Torrent streaming

- `TorrentSession` owns one librqbit session on a multithreaded Tokio runtime. Callers configure
  DHT, trackers, listener and interface settings through librqbit's session options. The Linux
  transport uses rustls with the RustCrypto provider. The workspace patches librqbit's hashing
  adapter to implement SHA-1 and SHA-256 with RustCrypto.
- `prepare` waits for the opening 64 KiB, or the whole file if smaller, and reads the MP4
  `moov` or Matroska `Cues` element. It seeks past bulk media while checking index metadata.
  The startup deadline bounds the wait. The caller retains the prepared file while opening
  `akaru-torrent://<info-hash>/<file-index>`. mpv reads the file directly using
  `mpv_stream_cb_add_ro`.
- Each reader has one native librqbit cursor. Its sequential queue prefers the next 8 MiB
  before the following 24 MiB. During startup a companion cursor targets the final 4 MiB
  when a cursor slot is available. The index scan still seeks directly to each required index
  element. Playback seeks move the reader's native window and reset supplemental prefetch.
- Read-ahead uses about 30 seconds of the audio and video bitrate measured by mpv. While
  measurements are unavailable, file size and media duration estimate the bitrate when
  duration is known. The target starts at 32 MiB and adapts between 32 and 128 MiB. Once a
  reader's native window is verified complete, the prefetch cursor can cover the first gap
  beyond it, within the target as rounded to pieces. The cursor is optional so reads and
  disk writes retain capacity. Each reader tracks its own byte position and prefetch lifetime.
- librqbit 9.1 exposes a fixed 32 MiB cursor window and interleaves all active cursors in
  one scheduler class before background pieces. The startup tail can interleave with the
  head, including with native read-ahead. There is no public per-piece priority, custom
  cursor size or way to cancel requests already assigned to a peer. Strict precedence
  across readers and a read-ahead window below 32 MiB require an upstream API with
  independently sized and ranked ranges.
- Linux tests observe the piece request order through a loopback TCP peer and check how
  bitrate and seeks change the supplemental window. The playback test serves a generated
  MP4 with DHT, trackers and local service discovery disabled. libmpv renders through its
  software context and the test checks exact seek positions and bytes read through the
  callback.

- The torrent search sheet filters results by provider, episode or whole title, resolution,
  release group and batch. Auto-selection ranks seeded releases first, then applies preferred
  provider and resolution, exact episode matches, release quality and seeder count. The file
  picker handles batches whose file cannot be determined from the episode number.
- Built-in downloads run as torrent jobs in Downloads and move the verified file into the
  configured download library. Paused jobs keep staged pieces for resume. The torrent magnet
  lives in the secret store. qBittorrent and Transmission use their configured RPC endpoints
  and manage transfers in the selected client.

### 2.6.3 Debrid

TorBox, Real-Debrid, AllDebrid and Premiumize accounts are connected in
Settings → Media sources.
API keys live in `SecretStore`. TorBox and Premiumize expose cache checks for automatic
playback. Real-Debrid and AllDebrid accept manually selected releases and prepare them as
transfers. The file selector uses the episode number in batch filenames and skips samples.
The resulting direct link is served to mpv through the loopback relay. Debrid download jobs
store the provider, transfer and file IDs and obtain a fresh link when they run or retry.

`akaru-debrid` implements `DebridProvider` with `account_status`, `check_cache`, `add`,
`poll`, `select_files`, `file_link` and `delete`. Polling backs off from one to ten seconds
and honours `Retry-After`. The app uses the provider's cache-only mode wherever available and
passes catalogue title and episode references to Downloads.

### 2.6.4 Online streaming

An enabled online-streaming extension supplies the series match, episodes and server sources.
The resolver searches the title's romaji and English names and then its aliases, preferring
an exact normalized match for the requested sub or dub. The drawer remembers provider,
server, quality and language for the title. A provider and language can also have a saved
series ID and episode offset. Episode lists stay in memory for 24 hours and stream locations
for 15 minutes. A provider update or settings change invalidates its cached results.

### 2.6.5 Loopback gateway

The desktop playback relay binds to loopback on a random port and exposes media through
unguessable paths. It fetches provider and debrid media on the public network, preserves
upstream range and content-type headers, and rewrites HLS playlists, segments and key URLs.
Provider headers are attached by the relay. Cross-origin requests carry the referrer and
origin when provided, with the remaining provider headers scoped to the original origin.
External subtitles use the same relay. Signed URLs stay out of player paths. External player
sharing and casting are outside the desktop playback relay's scope.

The player session adds subtitle files one after another once their video has loaded, because
mpv refuses them while a file is still opening. They keep the order of
`MediaSource::external_subtitles`, one that cannot be loaded is left out, and
`ExternalSubtitle::shown` marks the one to show at once. A slow subtitle server never holds up
the video.

### 2.6.6 Pasted web links

Spotlight can look up an HTTP or HTTPS link through `App::look_up_web_video`.
Magnet links and torrent files stay with the torrent handler. The app keeps the six
most recent answers in memory for 20 minutes. Offline mode blocks even cached lookups.
A playlist reports its total entry count and returns up to 100 playable entries within
the reply size limit. The tabs of a YouTube channel are joined into one such list.

Some sites hand over each entry of a list with all its choices, just like a single video.
Others, YouTube among them, only name it: title, link and at most a picture and a length.
`WebVideo::only_listed` tells such an entry, which has no choices yet. A list is therefore
played and saved with `WebPick::UpTo(height)`, the best quality up to a height, instead of
`WebPick::Quality`. `App::ready_web_video` looks an entry up just before it plays. A download
job of an entry starts as `WebVideoPlan::UpTo`: when its turn comes, the engine looks the video
up, picks the quality and settles name, path, picture and subtitles as `WebVideoPlan::File`, so
a hundred videos join the queue at once and a paused one keeps its file. An entry that is itself
a list is left out.

A video is known by its site and its id, so a short link, a full one and the entry of a
playlist all lead to the same download. Files from plain web pages have no lasting id
(`WebVideo::has_own_id`) and are known by their link. Their file name carries a short tag of
that link instead of the id.

A quality is named the way sites name it. The site's own note wins, and otherwise the size of
the picture inside a 16:9 frame decides, so a wide film of 1920 by 818 and an upright clip of
1080 by 1920 are both `1080p`. A subtitle track keeps the name the site gives it.

The desktop app runs `akaru-ytdlp` once per request. Only this executable links
`yt-dlp-rs`. Build it separately with `cargo build --locked -p akaru-ytdlp`. Built in the same
command as the app, it would switch `serde_json` to keep the order of keys in both.
The client checks `AKARU_YTDLP`, the app directory, `../lib/akaru` and then `PATH`.
It sends one JSON line, bounds replies and ends a lookup after 40 seconds. Closing
the pipe stops the helper. A lookup ends at once. A download first finishes the piece it is
writing, or ends FFmpeg and removes the half-made file, and after three seconds the client
kills it. A lock beside the unfinished file makes a resumed download wait for that. The helper
receives no account credentials, browser cookies or custom commands. On iOS the client
reports that the helper is missing.

The helper asks for exactly the picture and the sound that were chosen, by their names, and
refuses the job when the site no longer offers both, so a video is never saved without its
sound. It fetches the subtitles before the video. A pause can then fall anywhere without
losing them.

The helper prefers Deno 2.3 or later, then Node 22 or later. Without either runtime
it offers only HLS streams on YouTube. FFmpeg enables choices with separate sound.
The player loads both streams as one mpv edit decision list, including manual subtitles
as external tracks. The addresses of a site expire, often after a few hours. When one is
refused (HTTP 403 or 410), on opening or in the middle after a long pause, the app looks the
link up again and continues at the same place with the same subtitle, at most once every ten
minutes. Live and saved web videos bypass tracking and Discord presence. Live videos can only
be played.

A saved video lies under `Web/<uploader>/<title> [<id>]` in the downloads folder with its
picture and subtitles. The picture is only fetched from a public address, because the page
names it. A finished download replaces a file left there by an earlier one. The
site of the link stands in for a missing uploader, and also for one that is an e-mail address.
The card in Spotlight is described in
[6.5.15](6-interface-and-experience.md#6515-spotlight).

## 2.7 Auto-downloader

`akaru-autodl` evaluates candidate releases against a rule's titles, groups, resolutions,
required and excluded terms, seed count, byte limits, providers, and episode selection. Rules
add a signed offset to release episode numbers. Scoring profiles can award points, require a
match, or block a release, and can impose a minimum score and wait before dispatch. The wait
starts at the known airing time for the matching next episode and at first observation for other
releases. A higher-scoring match can replace a pending release during the wait.

Auto Downloader combines installed anime torrent providers' latest results and targeted
searches with RSS feeds entered in Settings. RSS uses `feed-rs` and reads seed counts and sizes
when the feed provides them. Rule simulation uses the same inputs and evaluator and returns
ranked matches without creating download jobs. Feed URLs and transfer sources are held in the
profile's secret store.

Automatic polling runs while the desktop app is open. Rules for tracked titles are checked
every five minutes during the four hours after their AniList airing and hourly outside that
window. The poller also checks at the airing itself. Rules, scoring profiles, preferences, queue
items, and terminal history are stored per profile. The queue retains transfer identifiers so
Akaru can resume observing a job after restart.

Built-in librqbit and debrid jobs use the unified Downloads engine and carry canonical title
and episode references. qBittorrent Web API v2 and Transmission RPC jobs write under the
selected library folder. A path mapping covers clients that mount the same folder at a
different location. Akaru records completed file fingerprints with their exact match hints.
Notifications for queued, started, finished, and failed jobs can open the title.

## 2.8 Media servers

**Capability traits** replace Satra 2's 86-member `MediaServerClient`
(`lib/media/media_server_client.dart:122`):

| Trait | Covers |
|---|---|
| `Browse` | Libraries, paging, filters, sorts, genres, folders, children |
| `Search` | Items and people |
| `Hubs` | Continue watching, next up, recommendations, related |
| `WatchState` | Mark watched, progress, rating, favourite |
| `Playlists`, `Collections` | Create, update, reorder, delete |
| `MetadataEdit` | Edit fields, fix match, tags |
| `PlaybackInit`, `PlaybackReport` | Decisions, transcode, timelines, scrobble rules |
| `DownloadResolve` | Direct file URLs for every part |
| `ExternalIds` | Both directions of ID lookup |
| `LiveTv`, `Dvr` | Channels, guide, recordings, rules |
| `Music` | Artist discography and tracks, audio playlists, lyrics, instant mix |
| `AccountPrefs` | Server-side audio and subtitle preferences |
| `LibraryEvents` | Change notifications |

A source returns `Option<&dyn Trait>` for each capability, so local files, torrent sources and
extensions implement only what they support, and the UI asks capabilities instead of checking
`is PlexClient` (Satra 2 does that 20 times, plus 51 `MediaBackend.plex` branches).

**`ServerSession`**: one record per server owning its client, chosen endpoint, health, relay
re-probe timer, token reference and library-event socket. `ServerRegistry` holds them in one map,
replacing the 16 parallel maps in `multi_server_manager.dart:73-227`.

**`ServerProfile`**: backend, dialect, version and negotiated features, replacing both
`ServerCapabilities` and the 26 dialect getters, and allowing version-gated behaviour.

**Policies changed by the rewrite**: never send a token to a candidate before an unauthenticated
identity check (Satra 2's race probes HTTP LAN fallbacks with `X-Plex-Token`); prefer HTTPS over
latency for Jellyfin and Emby (Satra 2 picks by latency alone and tries `http:8096` first);
batched requests instead of per-BoxSet and per-match fan-out; library events invalidate the HTTP
cache.

**Porting strategy**: each backend crate is written against recorded HTTP fixtures derived from
Satra 2's contract tests (`plex_client_http_contract_test`, `jellyfin_client_failures_test`,
`media_browser_dialect_test`, `multi_server_manager_test` and others), so every server quirk
listed in [part 4, section 4.8](4-current-codebase-audit.md#48-hard-won-behaviours-to-carry-over)
is a failing test before it is code.

### 2.8.1 Phase 1 implementation

The facade owns a `ServerRegistry` for the active profile. It restores sessions in the
background using `server_profiles` records in redb and opaque references to tokens in the
platform secret store. A session verifies the saved identity before making an authenticated
health request. Restoration reports online, offline, unauthorized, forbidden or unavailable
credentials per saved server. Profile switches cancel outstanding commands and views and build a
registry for the incoming profile. A saved installation identifier keeps the same device
identity across restarts.

Linux bridge import preserves connection identities, candidate endpoints, account metadata and
profile links in the core `connections` and `profile_connections` tables. The facade can read
them through `AppScope::records()` and use the existing sign-in flow to establish sessions and
store credentials. Imported endpoints still pass the server identity and transport checks
before use. The diagnostics export receives server kinds and endpoint URLs from the facade.
Its default bundle omits endpoint addresses.

`PlexAuth` creates PINs and reads server resources from the configured Plex account authorities.
`App::start_plex_sign_in` returns the PIN code and browser URL. `poll_sign_in` returns a pending
state, a list of Plex resources, or expiry. `select_plex_server` connects the chosen resource and
saves its server-scoped token. `sign_in_with_password` handles Jellyfin and Emby.
`start_quick_connect` initiates Jellyfin Quick Connect, and polling exchanges approval for a
session. Challenges expire and can be canceled. Their codes and resource tokens stay in the
active profile's memory. A successful connection writes the secret and its reference before
publishing the session. A failed record write removes the uncommitted secret.

MediaBrowser discovery uses public identity before password sign-in or Quick Connect. It
accepts explicit URLs or shorthand, keeps reverse-proxy prefixes and prefers a verified HTTPS
endpoint. Unreachable explicit endpoints can be retained as candidates and must pass a new
identity check on failover. Unreachable shorthand guesses are dropped.

The server HTTP client shares a bounded request pool and a governor bucket. A
credentialed request is scoped to the verified origin and base path. Plain HTTP
requires the caller's LAN HTTP authorization. Identity probes follow same-host
redirects and can upgrade to HTTPS. Credentialed HTTP and WebSocket handshakes
refuse redirects. Account requests go to the explicitly configured Plex account
authority and use the same redirect refusal. The server client uses no cookies
or implicit proxy and disables reqwest's internal retries. Reads have one
jittered retry budget, with alternate endpoints probed without credentials.
The extension HTTP profile keeps its existing policy.

The HTTP cache is an in-memory cache per server client and credential scope.
It uses the request path and complete query, a 30-second fresh window, a
five-minute transport-failure window, an 8 MiB byte budget and a 256-entry cap.
Library events invalidate all entries on that client, including pending fills.
Authentication refusals, explicit absence and decode errors surface separately.
Durable offline data and connection preferences live in the store integration.
The HTTP transport uses reqwest's connector timings. Notification sockets use
the explicit 50 ms resolution preference and 250 ms connection stagger in
`akaru-net`; the system resolver supplies addresses for real hosts in one call.

The facade merges home hubs by kind, giving Continue Watching, On Deck and Recently Added
separate collections. Source IDs namespace the rows across servers. Libraries request pages
using the backend browse capability and expose the request state alongside the card diffs.
Title details load season and episode pages through the same capability. The remote watch
command uses the server's watch endpoint and publishes the change after it succeeds.

Playback initialization uses the backend's version and transcode decision. URLs and headers
are returned separately, and headers are authorized against the verified origin and path
prefix. The platform player adapter must enforce that credential boundary through media and
subtitle redirects. The facade accepts lifecycle events and whole-title progress, including
the negotiated play session, selected media version and stream indices. It serializes reports,
limits steady reports to one per ten seconds and sends state transitions and seeks immediately.
Jellyfin and Emby report the stop through their normal session endpoint. MediaBrowser
notification adapters scope their token parameter to the verified WebSocket handshake.
Emby sends its capabilities POST before subscribing.

**Plex video history.** One playback session owns a fresh `X-Plex-Session-Identifier` across
stream requests, relay requests and timeline reports for every part. The player reports the
first ready position, pause and seek changes, the watched threshold and the final position.
Plex's `LibraryVideoPlayedThreshold` is cached per profile and server for offline use. The
fallback is 90%. Only a successful report at a positive position below that threshold arms
a crossing. If a later report in the session reaches the threshold, including on the stop,
Plex records the play. A completed session without that crossing gets one explicit
`/:/scrobble` after the stop. This covers a seek straight from zero and a resume that
stays above the threshold.

The last part ending, accepting the Up Next offer and automatic advance finish the title at
its full duration. Closing or skipping earlier keeps the actual position for resume.
When the catalog selects a library file, it retains local playback and catalog tracking
and reports to the first matching connected Plex copy in source preference order.
The player passes native paths to mpv for both library files and downloads so its current
file check matches the path returned by mpv.

Replay tests compose the loopback HTTP recordings in `fixtures/servers` to cover Plex PIN
and resource selection, Jellyfin and Emby password sign-in, Jellyfin Quick Connect, restart
restoration, hub and library queries, title navigation, watch commands, playback and timeline
reporting. External ID lookup checks aliases and candidate IDs while retaining distinct
editions. Advanced filter schemas, provider-specific extra hubs and automatic library
notification subscriptions remain separate work.

**Test kit (`crates/akaru-testkit`).** A crate used only as a dev-dependency. `Replay` plays recorded
exchanges in order and fails on any extra request. `Server` answers through a closure and logs
requests. `routes::serve` serves fixed pages by path. The kit never depends on a provider crate: a
provider's own tests pass it a connection. A new provider runs the shared contract:

- `check_source` for a media server: libraries load, an absent item is `None`, a refused item is an
  error, and stream credentials stay on the server's own address.
- `check_debrid` for a debrid service: no request without a key, typed errors for a rejected key, a
  rate limit and a malformed reply, no retry, and no request to a redirect target.
- `check_tracker` for a tracker: one renewal and one retry after a 401, a typed rate limit, no request
  after disconnect, and no request to a redirect target.

A contract holds only what every current provider does.

### 2.8.2 Artwork

`App::artwork` takes the server ID, a path from the card or episode, and a slot size in physical
pixels. The server adapter supplies a bound image request through `akaru-net`. Plex supplies a
photo-transcoder request and signs its nested artwork path at request time. Jellyfin and Emby
use the image endpoint with size parameters. A profile, server and credential namespace keeps
cache hits inside the signed-in account. The request cache key includes the artwork path and
its revision tag when supplied, size, fit, and blur setting.

`akaru-images` decodes PNG, JPEG, WebP and GIF in Rust on the blocking pool. It limits input
bytes, decoder allocation and dimensions, resizes to the requested slot, and can render a
pre-blurred backdrop. It atomically publishes processed PNGs under content hashes, with
a separate request index, and caps the disk cache at 512 MiB by default. A 32 MiB LRU holds reusable RGBA buffers. Resource requests for the
same image share the cache fill. Slint can copy the RGBA bytes into its image buffer on the
UI thread. UniFFI returns a file path and dimensions for the native image loader.

The desktop asks for covers at 480 × 720 and stores them on disk in that size. Only the library grid
hands the graphics card a smaller copy: 240 or 320 pixels wide, or the whole cover when a card needs
more. The step is the wider of a grid card and the hero cover, times the scale factor and the hover
zoom, so a picture is never enlarged. It follows a change of the window, the scale factor and the card
size. The copy is made on the loading threads and is held under its own key beside the whole cover,
so the title page, the hover preview and every other page load and show the whole one.

## 2.9 Downloads and offline

**Engine (`crates/akaru-downloads`).** A self-contained Rust download engine independent of the UI, persisted in `akaru-store` (redb) records. The state machine persists snake-case string states (`queued`, `waiting`, `running`, `paused`, `failed`, `completed`) with typed `WaitReason` values (`ServerLimit`, `HostLimit`, `GlobalLimit`, `Offline`, `DiskFull`, `RateLimited`) and typed `DownloadErrorClass` values. 401, 403, 404 and other 4xx responses, invalid URLs or playlists, encrypted HLS, checksum mismatches and invalid paths are permanent. DNS failures, refused connections, timeouts, 5xx responses, 429 (`RateLimited`) and `CredentialsUnavailable` are retried with backoff, because a home server is often only briefly unreachable.

**Payloads.**
- `WebVideo` saves the page link and format IDs. Each attempt resolves fresh media
  addresses. The helper keeps resumable streams in the job directory, reports
  “Joining sound and picture” during a merge and saves manual subtitles. The engine
  publishes the finished file at `Web/<uploader>/<title> [<id>].<ext>` with local
  artwork and subtitle sidecars. A marker file `moving` lies in the job directory while
  the files move, so an interrupted move is finished by the next attempt. One saved copy
  per link and video ID is shared by its owners.
- `HttpFile`: single files or ordered multi-part episodes (`HttpPartPayload`) fetched via `ScopedClient::fetch_stream` with HTTP `Range` `.part` resume across retries and restarts, and optional MD5/SHA-256 verification. URLs come from the `PlexClient` and `MediaBrowserClient` `DownloadResolve` implementations. Server credentials are never stored with a job: an `HttpSource` names its server (`SourceAuth::Server`), and the engine asks the app's `CredentialHeaders` provider for that server session's headers on every request. A server that is not connected fails the attempt with `CredentialsUnavailable`, which is retried. Torrent file selection is not a `Payload` variant because `akaru-torrent` does not expose per-file disk download, progress, or cancel APIs without `akaru-player`.
- `HlsVod`: native M3U8 master and media playlist resolver selecting the highest-bandwidth playable variant and assembling MPEG-TS segments into `.ts` or fMP4 `#EXT-X-MAP` initialization + media segments into `.mp4` with byte-range support and AES-128 rejection, without requiring external `ffmpeg`.
- `FileSet`: ordered multi-file chapters or books (fed via `App::enqueue_file_set`) tracked and reported by completed file count (`completed_units / total_units`).

**Scheduling and storage.** Enforces per-server concurrency (`Plex` = 1 at a time), per-host and global limits, exponential backoff on transient failures, `Retry-After` backoff on HTTP 429, no auto-retry on permanent errors, preflight and write-time disk-full checks (`QueueHaltReason::DiskFull`), and restart recovery re-queuing interrupted `running`/`waiting` transfers without discarding `.part` progress. Files live under `$XDG_DATA_HOME/akaru/downloads` (or a user-configured `custom_root`) while the store saves only relative paths, sanitized names with Windows reserved-name guards, length bounds, Satra 2's 8-character MD5 item tag, and companion artwork, subtitle sidecars (`.vtt`/`.srt`/`.ass`), and `chapters.json`.

**Engine layout.** `engine/mod.rs` holds `DownloadEngine`, its tables and the queue methods. `engine/scheduler.rs` picks jobs and changes waiting states, `engine/worker.rs` runs one job per payload kind, and `engine/http_transfer.rs` makes resumable requests with credentials, range checks and checksums. `engine/files.rs` finds and deletes local copies, `engine/progress.rs` measures speed and publishes progress, `engine/offline_log.rs` and `engine/sync_rules.rs` hold those records, and `engine/satra2.rs` imports Satra 2 records.

**Rules a change to the engine must keep.**
- Scheduling decisions use a snapshot. A transition is dropped when the job was paused, removed or replaced in the meantime.
- Pause, offline mode and removal write their own state. A cancelled worker writes nothing, so it cannot undo a later resume.
- A failed job stays `failed` until a worker can take it. Writing `queued` or a concurrency wait first would lose the attempt count.
- Only the scheduler clears a disk-full halt, and it wakes every job waiting for space together. It does so when there is room, or when the job that ran out of it was paused or removed. When the needed size is unknown, it waits until more space is free than when the halt began. A web video that finds no room while its sound and picture are joined asks for the size of both once more.
- A `.part` prefix survives until a valid, non-empty replacement chunk that fits on disk has arrived. A bad range reply gets one plain request.
- Only 200 and 206 replies carry media. A short body stays resumable and is never published as a complete file.
- Measuring a server part uses the same credential and address checks as the queue and follows no redirects.
- A trip plan (`downloads/trip.rs`) takes the next episodes in order. Only the first recommendation of a season may expand it, and nothing is planned past an episode that couldn't be measured or doesn't fit. Starting the plan queues exactly the requests that were measured and deletes nothing.

**Ownership, deduplication, and offline bridge (`akaru-app`).** Multiple profiles share downloads through `DownloadOwner` links keyed by `global_key` (unlinking deletes files on disk only when no owners remain). Canonical matching over `TitleKey` + `EpisodeRef` deduplicates across sources and ranks copies to pick the best available source. A media server counts its episodes anew in every season, so that match alone would mix up seasons: two different items of one server are never the same episode, and two copies must agree on the season when both know it (`DownloadItemMetadata::may_be_the_same_episode` in the queue, `SavedEpisode` for the marks on a title page and for the copy that plays). A download from a server is stored under the identity its stream would report (`PlaybackIdentity::for_server`), so progress and watched marks reach the same episode either way. Local completed copies are surfaced first everywhere (`"This device"`, `Home`, `Title`, binge queues, and `PlaybackSession::from_local_copy`). Satra 2 v25 bridge tables (`items`, owner links, sync rules, offline play history, and offline progress ops) are preserved directly ([Bridge format](satra2-bridge-format.md)).

**Saved titles.** `App::saved_title` (`downloads/saved_titles.rs`) builds a title page from the saved copies alone. `catalog_title` falls back to it when the server of a title can't answer, whether offline mode is on or the server is off, so Downloads, search and links open the same page either way. It lists only what is saved, by the season numbers kept with each copy, and says so where the description would be. Only a server's season number counts (`DownloadItemMetadata::server_season`): a torrent, debrid or online copy is filed under season 1 whatever the show, so it takes the season that a server copy of the same title has, and Downloads names no season for it. `App::episode_copies` leaves out the copies of a server that is out of reach, so Play goes straight to the file. Without any copy left, the error names the reason: offline mode, a server that doesn't answer or a refused sign-in. The poster and backdrop of a show are saved once in the show's folder, the still of an episode beside its video as `.thumb.jpg`. A picture that several downloads share is removed together with the last of them. Older versions saved an episode's still as `poster.jpg` in the season folder; a title page uses such a file as a backdrop, never as a poster. The Saved list in Downloads shows what `App::saved_poster` finds. A Download button looks in the queue first: an episode that is already there costs its server no request, `ActionOutcome::DownloadQueued` counts only the new ones, and a season that adds nothing gives the first real reason.

**Offline mode.** `App::is_offline_mode` is the only place that knows whether it is on. Two gates hold whatever a page does: `ServerHttp::while_allowed` answers every request to a media server with `ServerError::Offline`, and `ArtworkCache::while_allowed` downloads no picture, while pictures on disk still show. Pages ask `Context::is_offline` before they load anything and say why they stay empty. `Context::sample` is something else: it marks the built-in sample app (`--offline`), whose titles are made up. `Context::is_offline` holds there too; only code that depends on the sample titles asks for `sample` itself.

**Servers that come back.** `media/reconnect.rs` asks a server that was off when Akaru started again after 10 seconds, then after twice as long each time, up to every five minutes. Try again (`MediaProfile::restore_or_retry`) and turning offline mode off ask at once. When such a server answers, `DomainEvent::ServerConnected` makes the window load Home or Libraries once more if it had to open without it (`Router::fill_with_its_server`). A refused sign-in alone starts no further try.

**Offline progress log and sync rules.** Offline playback and manual watch toggles append `(item, profile, scope, revision, occurred_at)` entries to the offline progress op log. `App::sync_now` pushes local operations before pulling server state (comparing `occurred_at` against server `last_played`, replaying via Plex or MediaBrowser session APIs) and evaluates enabled sync rules (`Keep N unwatched` or `All`, with or without specials) to enqueue missing episodes and clean up watched ones when enabled.

A Plex download or matched file queues its latest position if playback is offline or
reporting fails. A new checkpoint atomically replaces that session's earlier progress.
Once online, Sync Now opens a fresh session for a partial resume point on a best-effort
basis. It sends the stopped timeline with `offline=1`, the original recording
time in Unix seconds as `updated`, and `continuing=0`. A queued completion also sends
one explicit watch mark unless Plex already observed the crossing during online playback.
A manual watch toggle uses its own watch endpoint and stays separate from playback.

## 2.10 Social and remote

**Watch Together** keeps Open Watch Party compatibility with a Rust client of its protocol
(WebSocket over rustls), the same sync parameters (500 ms tick, 350 ms deadband, ±4 % rate nudge,
seek beyond 2 s), and the matching cascade (exact item, then external IDs, then title and episode
numbers, then duration within 1,500 ms). A privacy setting leaves file names and server IDs out of
the shared descriptor, which Satra 2 always sends to public relays.

**Akaru Link** uses iroh to connect devices by their QUIC endpoint keys. Each profile
gets a device identity in `SecretStore` and a list of pinned peer keys in the local store.
An invitation carries the host key and address hints. For code pairing, the host shares the
invite address and an eight-digit SPAKE2 code. The QR carries its own random pairing secret.
Both screens show the authenticated peer and require confirmation. Invitations expire after
two minutes and allow up to five attempts. Revoking a device removes its key and permissions.

The versioned Link protocol carries bounded messages over bidirectional QUIC streams. iroh
supplies discovery, NAT traversal and encrypted relay fallback. A profile can share one
indexed local folder. Peers browse paginated file names, opaque IDs and sizes and request
bounded byte ranges by ID. The host resolves IDs against the shared folder and verifies the
resolved path stays inside it. The desktop uses the same seekable mpv stream callback as
torrents. The reader requests up to 1 MiB at a time and retains the current range for reads
and seeks. Disabling Link, leaving the profile, or enabling offline mode closes its endpoint.

A **Link watch party** starts from a file in the host's shared library. Paired devices join
after the host invites them, stream the same file and receive the host's playback state.
Every 500 ms, guests apply a 350 ms deadband, a rate adjustment of up to ±4 %, and a seek for
drift beyond 2 s. Playback state and the last 100 chat messages live in the host's memory.

**Companion Remote v2** is disabled by default. It requires both the profile setting and
permission on the specific paired key. The peer sends explicit Play and Pause requests
and receives the player's acknowledgement. Heartbeat requests update the connected-device
badge and remove controls for unavailable peers. The channel runs over Link and uses
the same authenticated keys.

**Akaru Host** lets a computer read novels aloud for its paired devices. It is off until
somebody turns it on in the settings of Akaru Link, and it works while Akaru is open there:
minimising the window changes nothing, closing it ends Akaru and with it the hosting. A device
asks for two things, which voices are installed (`Request::Voices`) and one line in one of them
(`Request::Speak`). The sound comes back while the computer still works on it, as 16-bit samples
in pieces with the words and their times so far. An empty piece every two seconds says that the
computer is still there. Letting go of the request stops the work.

- The computer's own reading comes first, and the lines of devices wait for it. While the
  computer reads with another model, a device hears that it is busy, so no model is loaded back
  and forth. Four lines can wait at once. A model nobody has used for five minutes is let go.
- While a device listens, the computer doesn't fall asleep by itself, but its display may turn off.
  Two minutes after the last line it may sleep again. Closing the lid of a laptop still ends the
  reading there.
- The voice of a computer is chosen like any other and stored as `TtsSettings::host`.
  `App::speak_with_progress` then asks the computer. When it can't be reached, says no, or sends
  no sound for 20 seconds, the device reads on with a voice of its own, from the word where the
  line broke off, and asks the computer again after a minute. Offline mode never asks it.
- A ping brings the present addresses of the other side, so a changed one is learned. The port
  stays the same after a restart while it is free. The IPv4 address of a Tailscale network is among
  them, because iroh reports the one of every network card that is up.

## 2.11 Music, live TV, Seerr, Discord, manga

- **Music** browses server music libraries and audio playlists through the facade. Plex
  resolves artist releases and album tracks from library metadata, creates station queues for
  instant mixes, and reads lyric streams. Jellyfin and Emby resolve tag-linked artists and albums
  through MediaBrowser. Jellyfin versions with the lyrics capability provide timestamped lyric
  lines. The facade normalizes the server formats and resolves the active LRC line at the
  playback position.
- **Music playback** keeps its queue in Rust and appends the upcoming stream to an audio-only mpv
  playlist using `gapless-audio=weak`. Each track has its own playback session for progress
  and scrobbling. Music pauses before video starts and stays paused until resumed. Linux media
  controls use the current track's artist, album and cached cover through MPRIS.
- **Live TV and DVR** port behind `LiveTv` and `Dvr`: channels, guide, What's On, favourites,
  recording rules, scheduled grabs, tuner release on dropped tunes. The guide uses a virtualized
  two-axis grid on both frontends.

  **As built.** `akaru-plex` reads channels from each DVR's lineup (`/livetv/dvrs`, the EPG
  provider's channel list, only channels the DVR maps as enabled) and the guide from the
  provider's grid, one day per request. A tune posts to the DVR's channel `tune` route, asks for an
  HLS direct-stream decision and plays `start.m3u8`; its capture buffer, when the server reports
  one, arrives as a `TimeshiftWindow`. `akaru-mediabrowser` reads Jellyfin and Emby `/LiveTv`
  channels and programmes and tunes through `PlaybackInfo` with `AutoOpenLiveStream`, reporting
  the session as playing before it returns. Every tune returns a `LiveStream` holding a
  `TunerLease`. Releasing or dropping the lease closes the server's live session exactly once
  (Plex: a stopped timeline and a transcode stop; Jellyfin and Emby: `/LiveStreams/Close` and a
  stopped report), and a heartbeat keeps the session alive while the lease is held. A tune runs
  detached with a 12-second limit, so a tune abandoned by its caller still releases when it
  finishes. Recording options come from the server (Plex subscription templates, Jellyfin and
  Emby timer defaults) as typed toggles, numbers and choices, and edits are checked against them
  before anything is sent. DVR lists bypass the 30-second request cache. The facade
  (`akaru_app::live_tv`) merges channels from every connected server, ordered by channel number,
  keeps per-profile favourites in `live_tv_favourites`, and builds a `Guide` for the week from
  local midnight. `Guide::now_next` and `Guide::window` binary-search each channel's programmes,
  so the grid creates only the rows and cells on screen. Live TV is unavailable in offline mode.
- **Seerr** lives in `akaru-seerr`, one client for the `/api/v1` API that Overseerr and
  Jellyseerr share, over `akaru-net`. Connecting first reads the server's public settings to tell
  the two apart and to offer only the sign-ins it allows: the profile's Plex account (Overseerr),
  a Jellyfin or Emby account (Jellyseerr), or a local Seerr account. Each profile has its own
  Seerr account. The store keeps only the address, product, user id, display name and
  permissions (`seerr_accounts`); the session cookie and the credentials that renew it sit
  together in `SecretStore` under `seerr/<profile>`. When the server rejects an expired cookie,
  the facade signs in again with them, keeps the new cookie and retries the call once.
  The facade offers discovery (trending, popular and upcoming films and shows), search, details
  with availability per season and in 4K, and requests with seasons, 4K, target server, quality
  profile, root folder and the server's default tags; the last four are offered only when the
  account may make advanced requests. It also lists the user's own requests and cancels a
  pending one. Failures are `SeerrAppError` variants.
- **Discord Rich Presence** lives in `akaru-discord`, a pure-Rust client for Discord's local IPC.
  Sharing is off by default and enabled per profile in Settings → App. Every running client
  receives the same activity, privacy changes and clears. Stable, PTB, Canary and arRPC can
  run together. On Linux and macOS Akaru checks `discord-ipc-0` through `discord-ipc-9` in
  the runtime and temporary directories, including the Discord and Vesktop Flatpak exports and
  Discord Snap directories under the runtime directory. Unix paths that point to the same
  socket share one connection. Windows uses the numbered `\\.\pipe\discord-ipc-N` pipes.
  Each connection handles its own handshake, replies, pings and shutdown. Ordinary reads
  and writes have a five-second timeout. While sharing an activity, Akaru checks for new or
  restarted clients on updates and every 20 seconds, even when the activity stays the same.
  Leaving the player, replacing the current item or reaching the end of its final part clears
  the video activity, including while Up Next waits for a choice. A late cover cannot restore
  it. Each client that may have received an activity gets an explicit clear with the same
  process ID. If the connection fails, Akaru reconnects to retry the clear until the client
  acknowledges it or a new activity replaces it. Closing Akaru allows up to two seconds
  for cleanup across all clients.
  Video shows as *Watching* and music as *Listening*. The activity's `status_display_type` is
  *details*, so the member list reads *Watching <series>*. Video puts the series on the first
  line and the episode code with its title (*S02E02 · Golden Light*) on the second, with start
  and end timestamps. Pausing drops both timestamps and prefixes the second line with *Paused*.
  *Show cover art* defaults to on. Playback tries public catalog posters first. For server items
  the player uses the series or movie identifiers and episode coordinates to resolve TVDB,
  TMDB or IMDb entries through the mappings index. A TVDB episode can also resolve through
  the public ani.zip and AniList data without a signed-in account. AniList supplies the cover
  for a match. A configured TMDB provider can supply a season poster for an unmatched show.
  Turning off covers skips playback poster lookups and removes artwork from the current
  activity. With covers off or no eligible image, Discord uses the Akaru application icon.
  Discord names and badges the activity with the registered application behind
  `CLIENT_ID` in `akaru-discord`, which is the Akaru application (1583620186580189247). Reading novels and books shows as *Playing* with *Reading <work>*, and the state line
  names the arc (with its parent arc), the chapter or section and progress in steps of 10 %, with
  the time since the reader opened. The kind (Light novel, Web novel or Book) captions the cover.
  Manga shows *Reading <work>* with the chapter, current page or spread and page count. A public
  cover and a *View on AniList* button accompany the manga when available.
  While read-aloud plays the activity becomes *Listening* and starts with *Read aloud by <voice>*.
  The novel page hands each chapter its work, kind, arc, cover and AniList id, preferring the
  arc's own cover, then its parent's, then the novel's, each falling back to its AniList cover;
  a chapter with an AniList id gets a *View on AniList* button. Turning off *Show what I'm
  reading* keeps all reading and narration private while video and music are still shared.
  Video or music playing within the last 15 s takes precedence over reading.
  Each profile stores hidden titles separately in `discord_private_media` (version 1). A video
  matches by its catalog identity and linked AniList, TMDB, TVDB, IMDb and server series or
  movie keys. Catalog playback, downloads, matched local files and streaming extensions carry
  these keys into the player. Manga and novels match by provider and work id or linked AniList
  id. Books use their item key and any AniList link. A downloaded novel chapter retains its work
  identity when opened from Downloads. A match clears the current activity immediately, skips
  Discord poster lookups and suppresses reading links. Private playback keeps its precedence so
  an open reader cannot replace the cleared activity. Sharing resumes on the next update after
  the title is unhidden.
  Artwork must use HTTPS on AniList, TMDB or Kitsu with no credentials, custom port, query
  string or fragment. Buttons only link to `anilist.co`. Private server artwork and extension
  assets are never sent, and nothing passes through a relay.
- **Manga** (decision D10, 3.1) uses installed providers, local CBZ archives and image folders.
  The native reader supports long strip, single pages and two-page spreads with prefetch. A
  profile keeps its provider matches, reader settings and page positions. Chapter completion stages
  a monotonic progress update in AniList's offline queue. The facade submits ordered page requests
  to the shared download engine and resolves credentials through SecretStore. Saved chapters use
  the local image-folder reader.
- **Layout of a manga page** (`akaru-slint/src/pages/manga_reader/paging.rs`). `MangaMode::Auto` is
  the default and `Surroundings::layout` settles it: a long strip for titles from South Korea, China
  and Taiwan and for chapters whose first pages are much taller than wide, two pages when the window
  is at least 1.3 times as wide as high, one page otherwise. It is settled again when the window
  changes, and the page being read stays. `MangaDirection::Auto` reads Japanese titles, and AniList
  titles whose country is not known yet, from right to left. The country comes with the cached title
  details, and a chapter waits for it at most two seconds. In a spread a picture that is wider than
  high stands alone and the pairs start again after it. A click on the left or right half turns the
  page; in a strip it moves to the next page edge, or by nine tenths of the window inside a page that
  is taller than that. Records before version 3 held the old defaults, so a stored long strip and
  left to right become automatic, while single, double and right to left stay as chosen.
- **Books and novels** use a native reflowable EPUB reader. The library collects local files, EPUBs
  from Jellyfin and Emby Books libraries, and EPUB or CBZ acquisitions from OPDS catalogs. OPDS
  Basic authentication uses per-profile credentials held in SecretStore. Linked AniList light
  novels advance chapter or volume progress through the reading queue. Native novel
  extensions supply categorized HTML chapters, which the reader can also save as EPUBs through
  Downloads. Reading positions are keyed by provider, work and chapter in the active profile.
- **Reading in offline mode.** Everything that would start a manga or novel provider, or ask a book
  server, an OPDS catalog or a picture host, calls `ensure_reading_online` first and gets
  `ReadingError::Offline`. Saved chapters and books are looked up before that, so they still open.
  A page turns an error whose `is_offline` holds into the offline notice (`reading::failure`), whose
  button leads to Downloads, where the saved chapters are.
- **Novel catalogue** (`App::novel_catalogue`, `reading/novels.rs`) fills the Novels pages before any
  provider is installed. `NovelCatalogue::rows` names the shelves of a kind and `pages` fetches
  them. Light novels come from AniList: all catalogue shelves of a page travel in one GraphQL
  document, so they cost one request of its shared limit. The reader's own lists are asked for apart
  from it, and only for titles whose details aren't saved yet. Web novels come from
  [MangaBaka](https://mangabaka.org/developers) (`akaru-metadata/src/mangabaka.rs`), which knows the
  language a novel was written in, its cover in several sizes, score, genres, other names, similar
  novels and its ids elsewhere. It needs no key. `mangabaka/search.rs` builds the questions,
  `mangabaka/series.rs` reads the answers entry by entry, so an entry that cannot be read never
  empties a shelf, and `mangabaka/turns.rs` keeps the two published limits, for searches and for
  everything else, across the whole app: five requests at once, then one at a time. A renewal in the
  background leaves three of the five to the reader, and an answer that says "too many" pauses
  everyone. `NovelCatalogue::batches` names the shelves that load together: all of them for light
  novels; for web novels the four that open the page. The others follow one by one once these four
  are there, so they never take a turn the top of the page is waiting for. Requests name only the
  software and stop as soon as offline mode is turned on. Both sources keep their answers for 30
  days: a saved page shows at once, is renewed in the background once it is older than six hours (a
  single novel after three days), and is all that is asked for offline. Adult tags are always left
  out, novels rated suggestive unless the tracking account allows adult content. A chapter count is
  only kept for a story that has ended, since a running one is rarely right.
- **Wide pictures of web novels** (`reading/novels/pictures.rs`). MangaBaka has none, so they come
  from AniList, looked up by id and never by name: the novel's own, else the one of its adaptation,
  else the one of the anime made from either. Up to 200 titles travel in one document. The address
  is saved per novel for 30 days, "none" for seven. Only the top of a page waits for them, four
  seconds at most and only when most of its novels are new; pictures that take longer are filled in
  once they are there (`pages_with_late_pictures`). The rows below and similar novels show the ones
  that are known and learn the rest for the next time. A search and the further pages of a list
  never look for pictures.

### Read-aloud for books and novels

The reader synthesizes speech locally, on a phone with the voices of the device unless somebody
chooses otherwise (part 8.5, "Read Aloud with the voices of the device"). Each profile selects its own model, voice, speed,
highlighting and advanced settings. The hardware check compares the catalog requirements with
logical processor count, physical memory, detected graphics memory and free space on the model
volume. It reports available memory separately. Missing graphics memory information can make the
estimate conservative.

The model list recommends Qwen3-TTS 0.6B where every requirement is comfortably met, including the
graphics memory, and Kokoro everywhere else. The recommended model is selected first until the reader
chooses one. A phone offers its own voices and Kokoro only.

Akaru shares model files across profiles in `tts/models/<model slug>` under the platform data
directory. Each file has an exact byte count and a SHA-256 digest. The installer requests
`https://huggingface.co/<owner>/<model>/resolve/<commit>/<path>` with the full 40-digit hexadecimal
commit ID from the catalog. Only the official `hexgrad` and `Qwen` owners are eligible. Kokoro's
four English pronunciation dictionaries are not published on Hugging Face, so they come from
`https://raw.githubusercontent.com/hexgrad/misaki/<commit>/<path>`, pinned and hashed the same way. Requests
carry no cookies or account credentials. HTTPS redirects stay on Hugging Face or its CDN.

Before downloading, Akaru checks free space for the remaining bytes across all files. It writes
each response to a sibling `.part` file and reports progress for the whole model. Cancellation or
a dropped connection leaves the partial data available for retry. A retry hashes the saved prefix,
requests the remaining byte range and checks the server's range before appending. A full response
replaces the prefix. Akaru checks size and SHA-256 as it streams, removes files that fail the
checksum and atomically renames each verified file into place.

The installer publishes `.verified` last. The marker contains the pinned revision. The model
appears installed only when the marker matches and all final files have their declared sizes.
A changed revision or an interrupted installation triggers verification of any completed files
on retry. Deleting a model removes the entire directory, including partial files.

The app loads one synthesizer on demand and replaces it when the model, thread count or device
changes. Loading and synthesis run off the interface thread in a dedicated thread pool. An explicit
thread limit takes precedence. Automatic mode gives Qwen half of the logical processors, at most
eight, because its products are limited by memory. On a phone Kokoro gets at most half of the
processors, whatever the limit says. `prepare_tts` loads the engine without speaking.
The reader calls it when the listening controls open, when the voice or device changes, and when a
novel opens after listening earlier in the same run. The voice button reads **Loading voice…** until
the engine is ready.

The reader synthesizes one sentence at a time. It prepares at least the configured number of
sentences ahead and continues until 240 characters are waiting, so a run of short lines cannot
outpace synthesis. The voices of a device are prepared in batches instead
(`pages/read_aloud/supply.rs`). Each listening run feeds one audio-only mpv session through a blocking mono
16-bit PCM stream, opened while the first sentence is still being synthesized. Its sample clock
covers the entire run, including the selected sentence or paragraph pauses. Word highlights use the
sentence start on this clock plus the engine’s relative timings, and between two words the reader
sleeps until the next one begins or ends, a quarter of a second at most. Pause preserves the queue. Stopping
or selecting a new line drops the queue, wakes the reader and signals the inference worker. WAV
export is separate from playback.

#### Preparing the text

Every engine speaks a `Script` (`akaru-tts/src/script.rs`), never the raw sentence. The script keeps
a map from every spoken byte to the source, so highlights follow the printed words even when “Dr.”
is spoken as “Doctor”. The rules run in one place and each has a test:

- The reader’s own corrections apply first, on whole words, ignoring case. The longest match wins.
- Numbers, years, decimals, money, percentages, times, units, ordinals, ranges and fractions become
  words. Roman numerals do so after words such as “Chapter” and after a ruler’s name.
- Titles and abbreviations are expanded, initials are spoken letter by letter, and shouted capitals
  become ordinary words while known acronyms stay.
- Stuttering keeps one repeat, stretched letters are shortened, and stage noises such as “Ngh” or
  “Haaah” become a short plain interjection or a pause, so the model has nothing to act out.
- Ellipses, dashes, brackets, emphasis marks and quotation marks become commas, full stops or
  nothing. A scene break or a line of symbols is a pause of 450 ms.

`Language::of` reads the language from the letters of the sentence. Qwen receives that language, not
the native language of the voice, so an English line in a Japanese voice is still read as English.
A voice of the device speaks its own language only. When it isn't English but the letters are Latin,
the rules that write out English numbers and titles stay off, and the voice reads them itself.
`Book::language` says what a book is written in: the letters decide between scripts, and
`dc:language` of the file between languages that share the Latin ones.

`TtsPronunciations` holds the reader’s corrections, for every novel and per novel, in its own
profile table. The Read aloud sheet edits them.

#### The engines

Both engines Akaru brings along are pure Rust. Kokoro-82M ports StyleTTS2 with an iSTFT decoder at 24 kHz on candle
and runs on the processor. English text goes through Misaki's gold and silver dictionaries and
inflection rules. An unknown word is pronounced by rule: as Japanese syllables when it can be split
into them, otherwise by English spelling. Only acronyms are spelled out. Context-dependent
pronunciation of heteronyms is not modelled. Its predicted phoneme durations map back to words, so
word timings are exact. Every English voice of the pinned revision is offered.

Qwen3-TTS 0.6B and 1.7B use Qwen's CustomVoice checkpoints, which carry nine preset speakers and
need no reference recording, with the matching 12 Hz speech tokenizer. Text goes through NFC,
Qwen2 token splitting and byte-level BPE. The talker samples the first code of each frame and its
code predictor the other fifteen; the decoder rebuilds 24 kHz audio, 1,920 samples a frame. Long
inputs split at up to 160 characters, preferring sentence and word boundaries. Rows of the text
embedding are read from the file when needed, which keeps 622 MB out of memory.

It has three back ends with the same sampler, prompts and checks:

- **Graphics card** (`qwen/gpu.rs`): the whole frame runs in wgpu compute shaders on Vulkan or Metal,
  the same wgpu that Slint uses. The processor only uploads the prompt and reads the codes. The codec
  runs there too. Work is handed over in turns of one or two milliseconds with at most one waiting
  behind the turn that runs, so a film or the interface never waits behind a whole sentence. Weights
  stay in the 16-bit format of the file and are widened in the shader. Automatic mode picks a discrete
  card with enough storage buffer space; integrated graphics stay on the processor.
- **Processor with AVX-512 VNNI** (`qwen/swift.rs`, `stack.rs`, `crew.rs`, `packed.rs`): weights are
  8-bit with one scale for every 64, activations have a sign and eight bits with one scale for every
  four. One team of threads stays together for a batch of frames. Its members claim the parts of each
  step from a shared counter, so a thread that the system pauses does not hold up the others.
  `qwen/waveform.rs` runs the filters of the codec in short segments and carries the end of each
  segment over to the next, so nothing leaves the cache and nothing is computed twice.
- **Other processors**: candle with the dense weights.

Parity is measured against Qwen's own implementation with greedy sampling (`qwen/talker/parity.rs`).
The graphics card and candle give the same codes for every frame. The rounded processor engine has a
first hidden state with a cosine likeness of 0.9997 and at least 45 of the first 48 codes.

On a Ryzen 7 9800X3D with eight threads and a Radeon RX 9070 XT, 109 invented lines take Qwen3-TTS 0.6B
0.36 seconds of work for each second of speech, on the graphics card and on the processor alike, with
every repeated attempt included. Kokoro takes 0.21 on the processor. A line that plays early starts
after about 0.4 seconds once the voice is loaded. A small job of another program waits 2.6 ms in the
middle and 5.7 ms at the 99th percentile while the card speaks, against 0.4 and 0.5 ms alone.

If no usable card is found when the voice loads, the processor back end is used. A card that is lost, runs out of memory or does not answer within five seconds ends the attempt. The
app then loads the processor back end and repeats the same sentence, so reading continues.

Sampling adds hashed Gumbel noise to the scores that pass top-k, top-p and the repetition penalty.
The noise depends only on the text, the frame and the codebook, so a sentence sounds the same each
time and the shader and the processor draw alike.

#### Keeping the delivery sane

`akaru-tts/src/delivery.rs` checks each sentence before it is played. From the syllables and the
punctuation it derives the shortest, usual and longest credible length. It rejects a piece that is
empty, too short or too long, or that holds one voiced sound for longer than the limit. The sentence
is then generated again with calmer settings, at most twice, and the least faulty attempt is kept.
Edge silence is trimmed for both engines, pauses inside a sentence are shortened to 340 ms, and a faint sound after a
gap at the very end is removed.

Only the first sentence of a run is played before it is complete, and only when it should last longer
than 2.7 seconds, in pieces that grow from half a second to two seconds. What has been played cannot be
taken back, so such a sentence is finished even if a later part fails a check. Every other sentence is
checked as a whole first. The model supplies no alignment.
Word timings spread the words over the audible parts by their length, so they do not drift in pauses.
Speed uses waveform-similarity overlap-add at 24 kHz to preserve pitch. If synthesis takes longer
than playback, the stream waits for more audio.

## 2.12 MPV integration

The mpv integration is Akaru's strongest asset and the most expensive part of Satra 2 to
maintain: 1,390 commits touch the playback stack, and the Android Kotlin core alone has 298 fix
commits out of 416. Akaru preserves its behaviour and collapses its four implementations into
one.

### 2.12.1 What stays

- **The libmpv build.** The pinned mpv-build artifacts and their app-critical patches:
  `vo=avfoundation` with host presentation, `vo=mediacodec` with letterbox fill, OSD vsync delay
  and video-rect handling, `vo-format-rejected`, Android surface size and colourspace, and
  `sub-video-rect-aspect`. Because the app depends on these patches, Akaru should own a fork of
  the build pipeline (tracking upstream), so a change upstream cannot break playback.
- **libass for all subtitles**, drawn inside the video output, never by the UI.
- **Every hard-won behaviour** listed in [part 4, section 4.8](4-current-codebase-audit.md#48-hard-won-behaviours-to-carry-over),
  each ported with its test.

### 2.12.2 The Rust player core

```text
           commands (typed, async)                  snapshot (ArcSwap, pulled)
UI ───────────────────────────────▶ PlayerSession ◀───────────────────────── UI repaint
                                        │   ▲
                         mpv_command_   │   │ events, observed properties
                         async, set_    ▼   │
                         property_async  libmpv  ── event thread drains mpv_wait_event
                                        │
                           VideoHost / presenter (native surface)
```

- **One `PlayerSession` per playback**, each with its own `mpv_handle`, an explicit session ID,
  and one event thread. No shared static channel and no ownership map (Satra 2's workaround in
  `player_base.dart:283-299` can skip native dispose and leak a core).
- **Typed commands** (`Pause`, `Seek { position, mode }`, `SelectAudio`, `SelectSubtitle`,
  `SetSpeed`, `SetDelay`, `SetZoom`, `SetHdrMode`, `SetDolbyVisionMode`, `ApplyShaderPreset`,
  `SkipMarker`, chapter and episode navigation). Satra 2's "virtual properties" intercepted by
  string on each platform (`hdr-enabled`, `dv-conversion-mode`, `content-frame-rate` and more)
  become enum variants that fail at compile time when misspelled.
- **One `Open { media, profile }` call** applies startup options as a profile and loads the
  file, replacing about 30 sequential awaited channel round-trips before `loadfile`.
- **Snapshot publishing**: the event thread folds observed properties into a `PlayerSnapshot`
  and swaps it into an `ArcSwap` cell with a change bitset. Position is never pushed per tick;
  the UI reads it on repaint. Discrete events go through an ordered listener. Statistics come from
  one snapshot call, not 34 property reads every 500 ms.
- **Track choice.** `MediaSource::tracks` carries a `TrackPlan`: the languages and the subtitle mode
  from the settings, and what the viewer last picked for this title. The session applies it in mpv's
  `on_preloaded` hook, when the tracks are known and nothing plays yet: a track chosen just after the
  start makes mpv read backwards while it seeks, and a film from a slow server then stands still.
  Tracks added later are considered again, but never after the viewer has picked a track of that kind. `alang` and `sid` are set with the file, so the wrong dub is not heard first.
  `tracks/choice.rs` holds the rules: a remembered track is found by language, role, title,
  channels and at last its place among the others; without one the first wanted language wins,
  whole subtitles come before signs, commentary comes last, and a file with none of the languages
  keeps its own default. File names and addresses are never stored.
- While a film opens, the snapshot stands at the position it was asked to start from. mpv names no
  time before its first frame, and a zero in between would be reported to the server as progress.
- **A film whose server is gone** has not ended (`PlayerSnapshot::is_cut_off`). mpv reaches the end of
  what it has loaded and calls that the end of the file. After a jump into a part it can't load it
  even names the length of the film as its place. So the snapshot remembers where a jump leads
  (`expected_position`) and stands there, until the film has played on for two seconds. The loss is
  known from mpv's log: an HTTP status, or the words of curl and FFmpeg for a line that gives no
  answer (`connection_lost`).
- **Linux media controls** expose the loaded movie, episode, or audio track through MPRIS2.
  Episode metadata includes the series and available season and episode numbers. Audio uses mpv
  tags and available server metadata. Artwork is a local file from the artwork cache or
  the saved resume frame. Clients poll position in microseconds, receive `Seeked` after a jump,
  and receive `PropertiesChanged` when playback, metadata, or capabilities change. Commands run on
  the Slint event loop. Next and Previous follow the play queue, playback history, and adjacent
  episodes. Stop exits the player and releases the bus name.
- **Only asynchronous property access** on the event path, so event delivery can never stall
  behind the main thread (a risk in Satra 2's Apple and Windows cores).
- **The session state machine** moves here from `video_player_screen.dart` and its 16 parts:
  open, reload, version and quality swaps in place, end-of-file and spurious-EOF recovery, seek
  ownership (trivial on the event thread), track selection (`track_selection_service.dart` is pure
  logic and ports directly), sync offsets, gapless audio, and display-match policy.
- **Common safety**, ported once from `shared/mpv/mpv_player_common.h`: `ytdl=no` before
  initialize, the error END_FILE log drain, bounded and UTF-8-sanitized node conversion, typed
  doubles with a C numeric locale, audio-device recovery with a budget, source tagging by
  `playlist_entry_id`, `keep-open=yes`.
- **Hang policy** from Android's `MpvOperationQueue`, applied everywhere: a write that hangs past
  6 seconds condemns the session (the user gets a restart, not a frozen app); slow reads are not
  fatal.
- **Bindings**: `libmpv2-sys` with a small safe wrapper of Akaru's own, not a high-level wrapper
  with its own threading model.

**As built** (`crates/akaru-player`):

- `PlayerSession::start(config)` creates and initializes the core and its event thread;
  `PlayerSession::open(media, config)` is the one-call form. A session that renders through
  `vo=libmpv` must create its render context from `session.render_source()` **before** the first
  `loadfile`, so presenters start the session, attach, and load when ready.
- **The sound output during a pause** (`output_rest.rs`). A desktop puts an output that plays
  nothing to sleep after about five seconds, and waking it swallows the first moment of sound: with
  EasyEffects in between, 110 to 130 ms on PipeWire even with a virtual card that wakes at once, and
  more with real hardware. The video profile therefore feeds silence while the film is paused
  (`audio-stream-silence`), so sound is back within 5 ms. After ten minutes the session lets the
  output go, so a forgotten film does not hold it. Play then reopens it, seeks to the same spot and
  waits 300 ms before it unpauses, so sound and picture start together. A pause during that wait
  wins. Only `StartupProfile::render_api` has these limits (`output_rest`); seeking and lip sync
  measured the same with and without them.
- **Louder than the source.** Up to 100 % the volume is mpv's own and no filter is in the chain.
  Above that mpv stays at 100 and one labelled filter, `@akaru-loudness`, adds up to 9 dB in even
  steps, followed by a limiter at 0.97 of full scale so peaks do not clip. The gain moves by at most
  2 % for every 64 samples, so a change does not click. mpv builds its filters again after a seek, a
  new file, an audio track change and an output reload, so the filter is refreshed with the newest
  gain before each of these. Going back to 100 removes the filter, which skips about 5 ms of sound.
  Sound that is passed through to a receiver, and an mpv without the filter, cannot be amplified:
  `PlayerSnapshot::volume_limit()` then says 100 instead of 150.
- `send(PlayerCommand) -> Completion<()>` is both awaitable and blockingly waitable. Commands
  compile against a working snapshot, and every property write is folded into that snapshot as
  soon as it is submitted, so relative commands sent back to back (volume up twice) compose
  instead of both reading the stale value. The snapshot is published once per drained batch.
- `PlayerSession::register_stream_protocol` accepts a read-only URI opener that returns a
  seekable Rust reader, size and optional cancellation callback. The player retains the opener
  until libmpv terminates. The cancellation callback runs concurrently with read and seek and
  should return promptly. Sources register before loading and must avoid calling back into the
  same libmpv instance from their stream callbacks.
- The §6.8.1 key bindings live in `akaru_player::keymap` as data (`PlayerKeymap`,
  `PlayerAction::player_command`), so every front end resolves keys the same way and only maps
  its own key events to `KeyChord`.
- The desktop player's **Settings → Shaders** menu offers Off, NVScaler, six ArtCNN presets,
  and Anime4K Fast and HQ in modes A, B, C, A+A, B+B, and C+A. It uses Satra 2's preset
  IDs and ordered chains. The binary embeds the shaders and atomically extracts each
  selected file under `$XDG_CACHE_HOME/akaru/shaders/<bundle-sha256>/` on first use.
  `ApplyShaderPreset` replaces mpv's `glsl-shaders` array in one write.
- The player reads the preset before loading a title, including at the transition to a
  prefetched next episode. NVScaler uses the decoded video parameters to skip HDR video.
  **G** temporarily disables shaders and can restore the preset within the current playback.
- `profile_player_preferences` stores selections by profile, property, and title scope.
  Episodes use their series identity across seasons. Movies, music tracks, and standalone
  files have individual scopes. Linked copies share a scope through the catalog's external
  IDs, and legacy server-title keys remain readable as aliases. Each title starts Off
  until the profile saves a preset. Picking Off removes the saved entry, and an unavailable
  preset ID resolves to Off.
- Pure policy is separate from the event loop and unit-tested on its own: `policy` (error
  END_FILE hold, hang verdicts, audio recovery), `tracks` (selection), `markers` (chapters,
  markers, seek segments), `display` (HDR and display-match decisions as data).

### 2.12.3 Presentation per platform

| Platform | Video path | What changes |
|---|---|---|
| macOS, iOS, iPadOS, tvOS | `vo=avfoundation` into an `AVSampleBufferDisplayLayer` owned by Swift `VideoHost`; `hwdec=videotoolbox` | SwiftUI overlays above the layer natively; EDR gated on peak luminance; zoom as a layer transform; nominal refresh rounding for tvOS display criteria; macOS PiP on public APIs only |
| Windows | mpv `--wid` child window with `vo=gpu-next` on D3D11 (the best HDR path) | Teardown order fixed: stop, then terminate, then destroy the window (Satra 2 destroys the window first). UI composition decided by the Phase 0 spike (decision D4): Slint rendered into a DirectComposition visual created topmost over the child window (the technique Satra 2's patched engine uses), or an OpenGL underlay through the render API as the SDR fallback. `display_mode_manager.cpp` ports to Rust with `windows-rs` |
| Linux (Wayland) | App-owned `wl_subsurface` below the Slint surface with its own EGL surface and the render API | Rendering moves to the presenter's render thread (Satra 2 schedules redraws on the GTK main thread); the subsurface position is set in Slint's before-rendering hook so it lands in the same parent commit as the UI frame; `mpv_render_context_report_swap` is called; colour management through `wp_color_management_v1` stays; a Vulkan render context or libplacebo path is evaluated to recover peak detection and Dolby Vision |
| Linux (X11) | OpenGL underlay in Slint's context through the render API | Satra 2 refuses X11 entirely |
| Android | `SurfaceView` stack under the UI: video, then the OSD and subtitle plane, then the Slint surface; `vo=mediacodec` for hardware decode | `MpvPlayerCore.kt` logic moves to Rust calling libmpv through the NDK; Kotlin keeps only surfaces, PiP, `preferredDisplayModeId`, frame-rate votes and the decoder-hold gate |

**Overlays.** Native UI draws above a transparent region over the video on every platform. The UI
reports the rectangles its controls occlude, and the core sets `video-margin-ratio` and subtitle
margins from them, instead of the UI pushing a video rect after each frame.

**Linux as built.** `akaru_present::DesktopPresenter` picks the path when it attaches to a Slint
component. With `PresenterPreference::Auto` it tries the Wayland subsurface presenter first and
falls back to the OpenGL underlay (`GlUnderlayPresenter`), keeping the `SubsurfaceError` that
caused the fallback for diagnostics; `PresenterPreference::OpenGl` forces the underlay. X11 always
gets the underlay.

The OpenGL underlay:

- It renders on the UI thread inside Slint's FemtoVG rendering notifier, in `BeforeRendering`,
  which runs after FemtoVG clears the window and before it draws the UI, so the video sits under
  a window whose background is opaque. It saves and restores the GL state around
  `mpv_render_context_render`, and calls `report_swap` in `AfterRendering`.
- mpv runs with `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME=0` and `video-timing-offset=0`, so a
  render never blocks the UI thread; the mpv update callback requests a coalesced redraw.
- FemtoVG renders both to the window and to its offscreen `take_snapshot` target bottom-up, so
  mpv always renders with `flip_y`.
- Slint allows one rendering notifier per window, so the presenter owns it and exposes
  `when_ready` and `on_frame` hooks; they run outside the presenter's internal borrow, so a hook
  may call back into it.
- The Wayland display is handed to mpv only on a hardware GL renderer; llvmpipe and other
  software renderers get none.
- Measured on KDE Plasma 6 Wayland (240 Hz, scale 1.5, RX 9070 XT, `hwdec` vaapi-copy), with the
  §6.7 chrome composited above 1080p24 H.264: 220 of 220 expected frames presented over 9.2 s,
  no mpv drops, slowest render 12 ms.

**Wayland subsurface as built** (`akaru_present::subsurface::WaylandSubsurfacePresenter`).

- It reads Slint's `wl_display` and parent `wl_surface` through `raw-window-handle` (winit 0.30
  backend), creates a child `wl_surface`, and makes it a desynchronized subsurface placed below
  the Slint surface, so the UI composites above the video wherever the window is transparent.
- A dedicated `akaru-wayland-video` thread owns the child surface, its own EGL context and
  `wayland-egl` window, and the mpv render context. It renders and swaps on its own, so video no
  longer touches the UI thread. It asks for a 10-bit `RGB10_A2` config and falls back to 8-bit.
- The UI thread only computes geometry in `BeforeRendering`: it sets the subsurface position so
  the move lands in the parent's next commit, and hands the logical and pixel size to the worker,
  which sizes the EGL window and sets the `wp_viewporter` destination. `set_video_rect` confines
  video to a rectangle; `None` means the whole window.
- `wp_presentation` feedback is requested for each new frame and counted as presented or
  discarded; it is exposed as `WaylandFeedback`.
- Colour: when the compositor's `wp_color_manager_v1` advertises parametric descriptions, BT.2020
  primaries and the PQ transfer function, the presenter builds an HDR10 image description for the
  child surface and subscribes to the parent surface's preferred description to learn the
  output's peak luminance. Each frame it runs the §2.12.4 `decide` with the video's dynamic range
  and that peak; when HDR output is chosen it switches mpv's render output to PQ at the source's
  peak (default 1,000 nits, clamped to 100–10,000), waits for mpv to confirm, and only then sets
  the image description, so a frame is never tagged with the wrong transfer. Dolby Vision profile
  5 and passthrough requests tone-map to SDR on this path.
- **A smaller picture beside the episode list.** mpv always renders the whole window. When the
  interface gives the video a smaller place (`DesktopPresenter::set_video_frame`), one extra pass in
  `frost.rs` copies the rendered frame, draws a blurred and dimmed copy over the window and the
  picture, scaled and with rounded corners, on top of it. The picture is cut to the shape of its
  place, so black bars of a window with another shape are left out. The frost behind the controls
  is drawn after that and therefore blurs what is really there. With the picture over the whole
  window the pass does not run. The Wayland subsurface and the OpenGL underlay (X11, Windows,
  macOS) share it. The software path has no pass: the interface moves its still picture itself.
  An OpenGL context older than 3.3 (or ES 3.0) reports `moves_video() == false`, and the list lies
  over the picture.
- Any setup failure (no Wayland handle, missing `wl_subcompositor` or `wp_viewporter`, EGL or
  render-context errors) is a typed `SubsurfaceError` and sends `Auto` to the underlay.

Globals found on the development compositor (KWin 6): `wl_subcompositor` 1, `wp_viewporter` 1,
`wp_color_manager_v1` 3, `wp_presentation` 2, `wp_fractional_scale_manager_v1` 1 and
`wp_fifo_manager_v1` 1, and no `wp_commit_timing_manager_v1`.

Measured on the same machine (KDE Plasma 6 Wayland, RX 9070 XT, `hwdec` vaapi), 1080p24 H.264
for 8 s under the §6.7 chrome:

| Path | Frames submitted | Presented / discarded | First frame | Slowest render | mpv drops |
|---|---|---|---|---|---|
| Wayland subsurface | 192 | 189–190 / 2–3 | 39–43 ms | 19–23 ms | 0 |
| OpenGL underlay | 192 | n/a | 96 ms | 27 ms | 0 |

The subsurface path also cuts UI frames from about 400 to about 105 over the same run, because
video frames no longer force a UI redraw.

**As built in the Slint player.** The player attaches `DesktopPresenter` to the window and
loads playback when the presenter is ready. Linux uses the Wayland subsurface when available
and falls back to the OpenGL underlay on X11 or XWayland. The profile preference can select the
underlay directly. Both paths support frosted player popups.

Offline verification used 1080p24 clips and an eight-second window run on KDE Plasma 6 with an
RX 9070 XT. The frame ratio uses the playback position after warm-up. Wayland compositor
counts cover the full run. KDE reported a locked desktop, so the Wayland runs confirm
submission timing and leave on-screen presentation and first-frame latency unverified.

| Clip and path | Frames after warm-up / expected | Compositor presented / discarded | First frame | Slowest render | mpv output / decoder drops |
|---|---:|---:|---:|---:|---:|
| H.264, Wayland subsurface | 168 / 168 | 0 / 185 | — | 29.55 ms | 0 / 0 |
| H.264, XWayland underlay | 170 / 174 | Unavailable | 50.3 ms | 19.72 ms | 4 / 0 |
| HDR10 HEVC, Wayland subsurface | 174 / 174 | 0 / 186 | — | 24.59 ms | 0 / 0 |

mpv identified the HDR10 clip as BT.2020 PQ with a 1,000-nit signal peak. The clip carries
mastering display metadata, MaxCLL of 1,000 nits, and MaxFALL of 400 nits. The test compositor
advertised an SDR preferred description and the presenter output SDR. Unit tests cover
PQ output selection and the preferred peak rules. Verifying HDR10 output on screen requires an
unlocked, HDR-enabled desktop and approval for any display setting change.

### 2.12.4 HDR, Dolby Vision and display matching

Policy lives in the core and is the same everywhere: when to enable HDR output, tone-mapping
choice, Dolby Vision routing (profile conversion, software reshaping on Android, passthrough
where available), refresh-rate and resolution choice, nominal-rate rounding, and settle timing
(wait 400 ms after HDR exit before restoring the rate). Mechanisms stay native: CCD and HDR
toggles on Windows, `CGDisplay` modes on macOS, `AVDisplayCriteria` on tvOS, display modes and
surface frame-rate votes on Android. On Android the display switch still happens between demux and
decoder creation by holding mpv at its `on_preloaded` hook.

### 2.12.5 Frame timing

Satra 2 sets no `video-sync`, `display-resample` or interpolation anywhere. Akaru keeps
audio-clocked timing as the default where display matching is active, and offers
`display-resample` with optional interpolation where it is not.

### 2.12.6 Thumbnailer

One service replaces Satra 2's three mechanisms (a second mpv in a Dart isolate writing JPEGs to
disk with hard-coded event IDs, a separate Linux-only hover-preview mpv still named
`com.plezy/hover_preview`, and BIF parsing):

- Server images first (Plex BIF, Jellyfin trickplay).
- Otherwise a single background mpv per media item using the software render API, keyframe-only
  seeks, optional hardware decode, and RGBA frames returned in memory.
- Cancellable, shared by scrub thumbnails and hover previews, cached by content hash.

As built: seek previews come from a `akaru_player::Storyboard`, a set of small JPEG frames for one
piece of content, and a `Thumbnailer` that fills it in the background.

- **Plan.** A storyboard divides the running time into slots of `duration / 600`, clamped to
  2 to 10 seconds (a 24-minute episode gets 600 slots of 2.4 s, a two-hour film 720 of 10 s).
  Segmented online streams (HLS) use 10-second slots so that each frame costs at most one segment.
- **Order.** Slots are filled coarse to fine in bit-reversed order (0, ½, ¼, ¾, …), so the whole
  timeline is covered at low density within the first few captures. The hovered slot comes before
  everything else for as long as the pointer rests on the bar, then the empty slots within eight of
  it. A hover interrupts the background capture that is running, and that slot is done again later.
- **Sweep.** `Sweep` says how much is read before anybody hovers. `Exact` (local files) decodes the
  exact frame of every slot. `Keyframes` (every network source) takes only the keyframe before the
  target, which covers everything from that keyframe to 5 s after the target. `HoveredOnly` reads
  nothing until the pointer asks. In every mode a hover with no picture within half a slot fetches
  the exact frame, also after the sweep is complete. A phone or tablet spares its battery and its
  data: `Keyframes` for a file on it, `HoveredOnly` for every network source.
- **Capture.** One software-rendered mpv per item, no audio and no subtitles, a 2 MiB demuxer
  cache, no read-ahead and no stream cache. HTTP is read in ranges of at most 1 MiB through a
  512 KiB buffer (`curl-max-request-size`, `curl-buffer-size`, and `request_size` for an mpv that
  reads through FFmpeg), so leaving a position costs little. Frames are 320 px wide (at most 240 px
  tall) in the picture's own shape, JPEG at quality 78. A slot whose keyframe is already stored is
  recorded without a second copy.
- **Events.** A capture waits for the reply to its own `seek`, then for `Seek`, then for
  `PlaybackRestart`; a load waits for its own reply, then `StartFile`, then `FileLoaded`. Without
  that order the end of the file before counts as a failed load, and the restart of an earlier seek
  gives a slot the picture of another moment.
- **Lookup.** The UI asks for the frame nearest the hovered time. The JPEG is decoded on the spot
  (well under a millisecond at this size) and the last 48 decoded frames are kept. A frame further
  away than one slot is never shown. The player looks for a new frame every 40 ms while the pointer
  is on the bar. While the next frame loads, the last one stays for 400 ms, so a moving
  pointer does not make the bubble flicker, and an empty frame of the same size follows until 3 s
  have passed.
- **Persistence.** `StoryboardStore` keeps one append-only journal per content key under
  `<cache>/storyboards`, restored on a background thread, so a second viewing has every frame
  before playback starts. A torn final record is truncated on open. The folder is held to 1 GiB
  by evicting the least recently opened journals.
- **Identity.** Content keys are a SHA-256 of a stable identity: the path, size and modification
  time of a local file; the server item, version and part for a server stream; the info hash and
  file index of a torrent; the file name and size of a debrid link; the episode for an online
  stream.
- **Server indexes.** For a server stream the app first asks the server for its own preview
  index through the `SeekPreviews` capability (`PlaybackSession::seek_previews`): the Plex BIF at
  `/library/parts/{id}/indexes/sd` when the part has `indexes="sd"`, Jellyfin trickplay tile
  sheets at the width nearest 320 px, and the Emby BIF at `/Videos/{id}/index.bif`. `bif_index`
  and `tile_index` turn them into frames (tiles are cut out of each sheet and re-encoded), thinned
  to one per plan slot, and `Storyboard::add_index` stores them. The journal marks an indexed
  storyboard, so the next viewing restores it without asking the server again.
- **Sources.** Local files, downloads, debrid links and online streams are generated locally, and
  so is a server stream in direct play when its server has no index. For a server stream that is
  remuxed or transcoded, `PlaybackSession::original_file` names the file behind it, which is read
  through the same relay with `HoveredOnly`; the transcode itself is never opened a second time.
  Torrents are read through `TorrentSession::preview_protocol`, which serves only pieces already
  downloaded and never asks peers for more. A seek that hits a missing piece makes a read fail,
  and the worker treats any failed read during a capture as a miss rather than a frame; such
  slots wait and retry with a growing delay (20 s up to 5 min). Trailers and web videos are read
  only while the pointer is on the bar and their frames stay in memory. Live TV and live web
  videos get no storyboard.
- **Courtesy.** For network sources the worker pauses while the player is buffering or seeking.
  A capture may take 5 s, or 8 s over a network. A source that cannot be opened backs off from 15 s
  up to 5 min. A hover shortens either wait to 3 s, and drops a connection that has been stuck for
  3 s. Media with no video track (or only cover art) ends with `NoVideo` and the seek bar shows
  only the time.
- **Trace.** The log says why a title has no previews: live, no video track, no known length, an
  original file the server does not name, or a source that was slow or could not be opened, with
  the wait before the next try. It never contains an address.
- **Stills.** `Thumbnailer::request` still renders an exact frame at any size for the poster
  still, cached by content key, size and a 1-second bucket.

### 2.12.7 External players

mpv and IINA through their JSON IPC socket with progress tracking (as Seanime does), VLC through
its HTTP interface, MPC-HC through its web interface, and any other player through a URL template.
Progress from external players feeds the same threshold and tracker logic.

As built (`akaru_player::external`): `launch` spawns the player and blocks for up to 10 seconds
while it connects to the IPC socket (created under `XDG_RUNTIME_DIR`), so callers run it off the
UI thread. The local HTTP probes for VLC and MPC-HC identify themselves only as `Akaru/<version>`.
URL templates accept `{url}`, `{title}` and `{start}`. `ExternalProgress::past_sync_threshold`
marks an item watched at 70 %.

### 2.12.8 Tests

The Windows property contract test becomes a cross-platform contract suite every presenter must
pass. `mpv_player_common_test.cpp`, the Linux lifecycle tests, `DecoderHoldTest.kt` and
`MpvOperationQueueTest.kt` port as Rust tests. A headless mpv (`vo=null`) runs the session state
machine in CI against sample media.

As built: the suite is the public module `akaru_player::contract`. A presenter implements
`ContractHarness` (a name, a startup profile, and an `attach` step) and runs the same cases
through `run_suite`. `HeadlessHarness` runs them in `cargo test -p akaru-player`, one test per
case. `generate_clips` uses `ffmpeg` to build the chaptered playback and colour-segment
thumbnail fixtures into the cargo target directory. On Linux, the shader contract test
renders the local-library Orbit of Ash fixture through surfaceless OpenGL. It checks mpv's
ordered shader paths, a changed frame, and the shader compilation log.
