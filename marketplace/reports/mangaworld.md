# MangaWorld (`mangaworld`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: no results |
| Payload SHA-256 | `0049c676b3900d23d45f3f50e0b917b056ec8360e5b520c5fb1459c31cb5dc0a` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `LoadDoc`, `Map`, `Number`, `Promise`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getAniListMangaDetails`, `getAniListQueryString`, `getConvertedIndex`, `getSettings`, `search`
- Placeholders: `api`
- Domains: `graphql.anilist.co`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getAniListMangaDetails`, `getAniListQueryString`, `getConvertedIndex`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://www.mangaworld.mx/archive?keyword=one%20piece` → 200
