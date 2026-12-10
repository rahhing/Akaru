# AniRena (`anirena`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `cf55e97608d126c7b203149d5a58dfa5b0e8df2141d343dc3489e61cceedc647` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `$scannerUtils`, `Boolean`, `Date`, `Error`, `LoadDoc`, `Map`, `Math`, `Promise`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: `$habari.parse`, `$scannerUtils.buildSmartSearchTitles`, `$scannerUtils.compareTitles`
- Provider methods: `afterDate`, `buildBatchQueries`, `buildEpisodeQueries`, `buildMovieQueries`, `buildSearchURL`, `buildSmartSearchQueries`, `fetchHTML`, `filterBatch`, `filterSmartResults`, `getLatest`, `getMediaMinDate`, `getSettings`, `getSettings_`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `isTorrentLikelyBatch`, `matchesMedia`, `parseHTML`, `parseSize`, `search`, `smartSearch`, `strip`, `zeropad`
- Placeholders: none
- Domains: `www.anirena.com`

## Runtime verification

- Methods at runtime: `afterDate`, `buildBatchQueries`, `buildEpisodeQueries`, `buildMovieQueries`, `buildSearchURL`, `buildSmartSearchQueries`, `fetchHTML`, `filterBatch`, `filterSmartResults`, `getLatest`, `getMediaMinDate`, `getSettings`, `getSettings_`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `isTorrentLikelyBatch`, `matchesMedia`, `parseHTML`, `parseSize`, `search`, `smartSearch`, `strip`, `zeropad`
- getSettings: valid
- Live `search("One Piece")`: results (100 results)
  - `GET https://www.anirena.com/?q=One%20Piece` → 200
