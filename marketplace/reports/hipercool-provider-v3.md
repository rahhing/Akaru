# HiperCool (`hipercool-provider-v3`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `b86503664eab4902465c300fc2024754fd3c65f64166a5692e899647e6dccae3` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `JSON`, `LoadDoc`, `Map`, `Math`, `Number`, `Set`, `String`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `buildAliasQueries`, `buildQueryInfo`, `chapterSortValue`, `extractChapterTokenFromUrl`, `extractImageUrl`, `extractMangaId`, `extractPageImageUrl`, `fetchAniListTitles`, `fetchWithRetry`, `findChapterPages`, `findChapters`, `getSettings`, `isValidChapterId`, `isValidMangaId`, `mergeChapters`, `normalizeChapterField`, `normalizeText`, `parseChapterElement`, `parseChapterPages`, `parseChapters`, `parseSearchResultItem`, `scoreResult`, `search`, `searchHiperCool`, `sortAndIndexChapters`
- Placeholders: none
- Domains: `graphql.anilist.co`, `lerhentais.com`

## Runtime verification

- Methods at runtime: `buildAliasQueries`, `buildQueryInfo`, `chapterSortValue`, `extractChapterTokenFromUrl`, `extractImageUrl`, `extractMangaId`, `extractPageImageUrl`, `fetchAniListTitles`, `fetchWithRetry`, `findChapterPages`, `findChapters`, `getSettings`, `isValidChapterId`, `isValidMangaId`, `mergeChapters`, `normalizeChapterField`, `normalizeText`, `parseChapterElement`, `parseChapterPages`, `parseChapters`, `parseSearchResultItem`, `scoreResult`, `search`, `searchHiperCool`, `sortAndIndexChapters`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `POST https://graphql.anilist.co` → 200
  - `GET https://lerhentais.com/?s=One%20Piece&post_type=wp-manga` → 200
