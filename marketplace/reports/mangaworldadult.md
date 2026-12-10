# MangaWorldAdult (`mangaworldadult`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `11d0daa03080d0f168dac9ef49085d1d5e751d87df338e11483dad74cdb0fb93` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `LoadDoc`, `Map`, `Number`, `Promise`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getAniListMangaDetails`, `getAniListQueryString`, `getConvertedIndex`, `getSettings`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `www.mangaworldadult.net`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getAniListMangaDetails`, `getAniListQueryString`, `getConvertedIndex`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://www.mangaworldadult.net/archive?keyword=one%20piece` → 200
