# MangaFreak (`mangafreak`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `cd548c38cf6fa4d0c0b94951a7170fa49273b09c2f5891350788c5e9a359ab56` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `LoadDoc`, `Set`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `images.weserv.nl`, `ww2.mangafreak.me`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (7 results)
  - `GET https://ww2.mangafreak.me/Find/One%20Piece` → 200
