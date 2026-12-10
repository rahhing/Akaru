# BatCave (`batcave`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.1.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as http-error: Error: BatCave: request failed with status 401 |
| Payload SHA-256 | `8553d7deb69fcc5372e377be36afda5b229036ec064f6d8ac66ee16ba7a91ccb` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Error`, `JSON`, `LoadDoc`, `Math`, `String`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_extractChapters`, `_extractData`, `_html`, `_loc`, `_req`, `_solveGuard`, `_toIsoDate`, `findChapterPages`, `findChapters`, `getSettings`, `search`, `trustCookie`
- Placeholders: none
- Domains: `batcave.biz`

## Runtime verification

- Methods at runtime: `_extractChapters`, `_extractData`, `_html`, `_loc`, `_req`, `_solveGuard`, `_toIsoDate`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; Error: BatCave: request failed with status 401)
  - `GET https://batcave.biz/search/One%20Piece` → 302
  - `POST https://batcave.biz/_v` → 200
  - `GET https://batcave.biz/search/One%20Piece` → 401
