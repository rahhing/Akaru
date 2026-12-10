# Chikari (`chikari`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `2f72d67139f9a445acdb84fbf643761de1d8d6a084fde348b73354f6a3f84473` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Infinity`, `Map`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `chikari.moe`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (3 results)
  - `GET https://chikari.moe/api/search?q=One%20Piece&include_novels=false` → 200
