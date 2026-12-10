# Nyaa Sukebei (`nyaa-sukebei`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.1.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `be303a02016020f9570a22f5dcfe894204f8efd9624b20281f288dcd17627b00` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `Date`, `Error`, `LoadDoc`, `Math`, `RegExp`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: `$habari.parse`
- Provider methods: `buildURL`, `getLatest`, `getProviderSettings`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseRSSFeed`, `search`, `smartSearch`, `toAnimeTorrent`
- Placeholders: none
- Domains: none

## Runtime verification

- Methods at runtime: `buildURL`, `getLatest`, `getProviderSettings`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseRSSFeed`, `search`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (28 results)
  - `GET https://sukebei.nyaa.si/?page=rss&q=One%20Piece&c=1_1&f=0&s=seeders&o=desc` → 200
