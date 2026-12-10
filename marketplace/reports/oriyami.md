# OriYami (`oriyami`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `fad97acd25406b08ed4cb3a9eddb3cd295647c151997bc2122d3d5dd65c7d424` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Map`, `Number`, `Set`, `String`, `URL`, `URLSearchParams`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `decodeFlightChunks`, `extractJSONArray`, `fetchJSON`, `fetchText`, `findChapterPages`, `findChapters`, `findFlightArray`, `getSettings`, `mangaURL`, `requestHeaders`, `search`
- Placeholders: none
- Domains: `api.oriyami.com`, `oriyami.com`

## Runtime verification

- Methods at runtime: `decodeFlightChunks`, `extractJSONArray`, `fetchJSON`, `fetchText`, `findChapterPages`, `findChapters`, `findFlightArray`, `getSettings`, `mangaURL`, `requestHeaders`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (2 results)
  - `GET https://api.oriyami.com/api/mangas/browse/?q=One+Piece&page=1&page_size=18` → 200
