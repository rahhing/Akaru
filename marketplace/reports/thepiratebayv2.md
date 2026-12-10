# ThePirateBay V2 (`thepiratebayv2`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 3.1.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `06fbc1f630d0ae68ad71143139c516c62a865bda2e0e073994e2fd7fa2d0d9b0` |

## Findings

None.

## Static analysis

- Host globals: `$scannerUtils`, `Array`, `Date`, `Math`, `Number`, `Set`, `String`, `encodeURIComponent`, `fetch`
- Host API paths: `$scannerUtils.getSignificantTokens`, `$scannerUtils.normalizeTitle`
- Provider methods: `baseTitle`, `belongsTo`, `buildAliasTokens`, `buildMagnet`, `episodeOf`, `extractResolution`, `formatBytes`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `hasEpisodeMarker`, `isBatchName`, `isBoundaryToken`, `isMovie`, `isTechToken`, `isVideoCategory`, `isYearToken`, `matchesEpisode`, `resolutionToken`, `sanitize`, `search`, `searchQuery`, `seasonOf`, `significantTokens`, `smartSearch`, `splitSeason`, `toAnimeTorrent`
- Placeholders: none
- Domains: `apibay.org`

## Runtime verification

- Methods at runtime: `baseTitle`, `belongsTo`, `buildAliasTokens`, `buildMagnet`, `episodeOf`, `extractResolution`, `formatBytes`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `hasEpisodeMarker`, `isBatchName`, `isBoundaryToken`, `isMovie`, `isTechToken`, `isVideoCategory`, `isYearToken`, `matchesEpisode`, `resolutionToken`, `sanitize`, `search`, `searchQuery`, `seasonOf`, `significantTokens`, `smartSearch`, `splitSeason`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (26 results)
  - `GET https://apibay.org/q.php?q=one%20piece` → 200
