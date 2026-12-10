# 3asq (`al-3asq`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `615e9651941c353a80e0602b68f26cf1dc53120c639164e5893b26cb5ab845a5` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `LoadDoc`, `Map`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `fetch`, `findChapterPages`, `findChapters`, `getSettings`, `parseChapters`, `search`
- Placeholders: none
- Domains: `3asq.org`

## Runtime verification

- Methods at runtime: `fetch`, `findChapterPages`, `findChapters`, `getSettings`, `parseChapters`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (7 results)
  - `GET https://3asq.org/?s=One%20Piece&post_type=wp-manga` → 200
