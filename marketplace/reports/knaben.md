# Knaben (`knaben`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.1.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `b5a0e696f51fa0fd53559ab146810d30a038e211432f9c3440f8f403ea1c85c3` |

## Findings

None.

## Static analysis

- Host globals: `$scannerUtils`, `Date`, `LoadDoc`, `Math`, `Number`, `Set`, `String`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: `$scannerUtils.getSignificantTokens`, `$scannerUtils.normalizeTitle`
- Provider methods: `baseTitle`, `belongsTo`, `buildAliasTokens`, `categoryFor`, `episodeOf`, `extractResolution`, `formatBytes`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `hasEpisodeMarker`, `isBatchName`, `isBoundaryToken`, `isMovie`, `isPartWord`, `isTechToken`, `isYearToken`, `matchesEpisode`, `parseDate`, `scrape`, `scrapePage`, `search`, `seasonOf`, `significantTokens`, `sizeToBytes`, `smartSearch`, `splitSeason`, `toAnimeTorrent`
- Placeholders: none
- Domains: `knaben.org`

## Runtime verification

- Methods at runtime: `baseTitle`, `belongsTo`, `buildAliasTokens`, `categoryFor`, `episodeOf`, `extractResolution`, `formatBytes`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `hasEpisodeMarker`, `isBatchName`, `isBoundaryToken`, `isMovie`, `isPartWord`, `isTechToken`, `isYearToken`, `matchesEpisode`, `parseDate`, `scrape`, `scrapePage`, `search`, `seasonOf`, `significantTokens`, `sizeToBytes`, `smartSearch`, `splitSeason`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (39 results)
  - `GET https://knaben.org/search/One%20Piece/2000000/1/` → 200
  - `GET https://knaben.org/search/One%20Piece/2000000/2/` → 200
  - `GET https://knaben.org/search/One%20Piece/2000000/3/` → 200
