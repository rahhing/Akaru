# Nyaa (Non-English) (`nyaa-non-eng`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `309aefd25121f2fb3f10c6b7704013618066437dc0d01f8fa113ed1841b2c2b2` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `Boolean`, `Date`, `Error`, `JSON`, `LoadDoc`, `Map`, `Math`, `Promise`, `RegExp`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: `$habari.parse`
- Provider methods: `buildBatchString`, `buildEpisodeString`, `buildPartString`, `buildSeasonString`, `buildSmartSearchQueries`, `buildTitleString`, `buildURL`, `extractPartNumber`, `extractSeasonNumber`, `getLatest`, `getProviderSettings`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseRSSFeed`, `search`, `smartSearch`, `toAnimeTorrent`, `zeropad`
- Placeholders: none
- Domains: none

## Runtime verification

- Methods at runtime: `buildBatchString`, `buildEpisodeString`, `buildPartString`, `buildSeasonString`, `buildSmartSearchQueries`, `buildTitleString`, `buildURL`, `extractPartNumber`, `extractSeasonNumber`, `getLatest`, `getProviderSettings`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseRSSFeed`, `search`, `smartSearch`, `toAnimeTorrent`, `zeropad`
- getSettings: valid
- Live `search("One Piece")`: results (75 results)
  - `GET https://nyaa.si/?page=rss&q=One%20Piece&c=1_3&f=0&s=seeders&o=desc` → 200
