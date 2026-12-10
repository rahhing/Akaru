# MangaKatana (`mangakatana`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `a053f1d82a31aa72186d371bcb950dc8fae32fc9ae236326e152346835d0434d` |

## Findings

None.

## Static analysis

- Host globals: `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `mangakatana.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (5 results)
  - `GET https://mangakatana.com/?search=One%20Piece&search_by=m_name` → 200
