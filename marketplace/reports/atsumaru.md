# Atsumaru (`atsumaru`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.1.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `605a77d6807f123050405e6136dc19f43aea1680375cecb79572b7352f1a5070` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `atsu.moe`, `cdn.atsu.moe`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (10 results)
  - `GET https://atsu.moe/collections/manga/documents/search?q=One%20Piece&query_by=title%2CenglishTitle%2CotherNames` → 200
