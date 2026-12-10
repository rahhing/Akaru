# EXT Torrents (`ext`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.4.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `32c5d7c7d008450e7a40648d28cfe73f973d78ba92ab455e8ba0d97218387c12` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$scannerUtils`, `Array`, `Date`, `LoadDoc`, `Math`, `Number`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: `$scannerUtils.getSignificantTokens`, `$scannerUtils.normalizeTitle`
- Provider methods: `baseTitle`, `belongsTo`, `buildAliasTokens`, `buildHeaders`, `categoryFor`, `cfCookies`, `cleanCookieValue`, `customUa`, `episodeOf`, `extractResolution`, `formatBytes`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `hasEpisodeMarker`, `idFromHref`, `initSession`, `isBatchName`, `isBoundaryToken`, `isCfBlock`, `isMovie`, `isPartWord`, `isTechToken`, `isYearToken`, `magnetForTorrent`, `matchesEpisode`, `parseDate`, `readCells`, `scrape`, `search`, `seasonOf`, `sha256Hex`, `significantTokens`, `sizeToBytes`, `smartSearch`, `splitSeason`, `toAnimeTorrent`, `toLatestAnimeTorrent`
- Placeholders: none
- Domains: `extto.com`

## Runtime verification

- Methods at runtime: `baseTitle`, `belongsTo`, `buildAliasTokens`, `buildHeaders`, `categoryFor`, `cfCookies`, `cleanCookieValue`, `customUa`, `episodeOf`, `extractResolution`, `formatBytes`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `hasEpisodeMarker`, `idFromHref`, `initSession`, `isBatchName`, `isBoundaryToken`, `isCfBlock`, `isMovie`, `isPartWord`, `isTechToken`, `isYearToken`, `magnetForTorrent`, `matchesEpisode`, `parseDate`, `readCells`, `scrape`, `search`, `seasonOf`, `sha256Hex`, `significantTokens`, `sizeToBytes`, `smartSearch`, `splitSeason`, `toAnimeTorrent`, `toLatestAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://extto.com/browse/?q=One%20Piece&cat=2&page_size=100` → 403, bot challenge
