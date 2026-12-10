# MangaLivre.tv (`mangalivre-tv`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.1.10 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `ca7003784f6af02865fe64ccc0c3516ffae7f624de21f8ce4b8a1678fabe9c32` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `JSON`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getHeader`, `getSettings`, `getToken`, `hasCredentials`, `search`
- Placeholders: `email`, `password`
- Domains: `slightly-free-mayfly.edgecompute.app`, `toonlivre.net`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getHeader`, `getSettings`, `getToken`, `hasCredentials`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://toonlivre.net/api/mangas/search?page=1&limit=24&sortBy=popular&sortOrder=desc&q=One%20Piece` → 200
