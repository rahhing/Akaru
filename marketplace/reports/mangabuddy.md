# MangaBuddy (`mangabuddy`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 2.4.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `dc27171769b9c47e6bc4da07704c33fc4aaa16d1d11045b4575c9d2548496d97` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `Infinity`, `JSON`, `Set`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `assignFallbackNumbers`, `constructor`, `fetchHTML`, `fetchJSON`, `findChapterPages`, `findChapters`, `getSettings`, `parseChapterNumber`, `search`
- Placeholders: none
- Domains: `api.mangak.io`, `mangak.io`

## Runtime verification

- Methods at runtime: `assignFallbackNumbers`, `fetchHTML`, `fetchJSON`, `findChapterPages`, `findChapters`, `getSettings`, `parseChapterNumber`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (10 results)
  - `GET https://api.mangak.io/titles/search?page=1&limit=10&q=One%20Piece` → 200
