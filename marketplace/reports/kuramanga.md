# KuraManga (`kuramanga`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `475241cd0980f4749a28cf26f9b3ee795e8d6783768bc1fc95a97593652414c2` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Set`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `kuramanga.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://kuramanga.com/search?ajax=1&page=1&name=One%20Piece` → 200
