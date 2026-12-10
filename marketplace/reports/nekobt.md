# nekoBT (`nekobt`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `77eeb5481273448fc461feddc13dcc7d041e929f73f3c0bcd61337d8f518b7cc` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Array`, `Boolean`, `Date`, `Map`, `Math`, `RegExp`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `computeQualityScores`, `countEpisodeMatches`, `executeSearchWaterfall`, `filterByEpisode`, `filterByMediaTitle`, `finalizeResults`, `formatBytes`, `getApiUrl`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `loadNbtTvdbMap`, `mergeResults`, `resolveNbtMediaId`, `sanitizeTitle`, `search`, `smartSearch`, `toAnimeTorrent`, `tryFullResponseUrl`, `tryQueryUrl`
- Placeholders: none
- Domains: `nekobt.to`, `raw.githubusercontent.com`, `tracker.nekobt.to`

## Runtime verification

- Methods at runtime: `computeQualityScores`, `countEpisodeMatches`, `executeSearchWaterfall`, `filterByEpisode`, `filterByMediaTitle`, `finalizeResults`, `formatBytes`, `getApiUrl`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `loadNbtTvdbMap`, `mergeResults`, `resolveNbtMediaId`, `sanitizeTitle`, `search`, `smartSearch`, `toAnimeTorrent`, `tryFullResponseUrl`, `tryQueryUrl`
- getSettings: valid
- Live `search("One Piece")`: results (150 results)
  - `GET https://nekobt.to/api/v1/torrents/search?query=One%20Piece&sort_by=best&limit=50&batch=false` → 200
  - `GET https://nekobt.to/api/v1/torrents/search?query=One%20Piece&sort_by=best&limit=50&batch=false&offset=50` → 200
  - `GET https://nekobt.to/api/v1/torrents/search?query=One%20Piece&sort_by=best&limit=50&batch=false&offset=100` → 200
