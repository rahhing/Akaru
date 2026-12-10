# MangaFlix (`mangaflix-ptbr`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `481d5c30fe9bfafc6cedec2fb901290d26670c6bb2387838b3643aa65e99e82e` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Date`, `Error`, `Math`, `Number`, `String`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `chapterNumberValue`, `chapterToDetails`, `constructor`, `dedupeChapters`, `fallbackSearch`, `findChapterPages`, `findChapters`, `getSettings`, `mangaToSearchResult`, `normalizeText`, `parseYear`, `requestJson`, `scoreSearchItem`, `search`, `sortSearchResults`, `toArray`, `uniqueStrings`
- Placeholders: none
- Domains: `api.mangaflix.net`, `mangaflix.net`

## Runtime verification

- Methods at runtime: `chapterNumberValue`, `chapterToDetails`, `dedupeChapters`, `fallbackSearch`, `findChapterPages`, `findChapters`, `getSettings`, `mangaToSearchResult`, `normalizeText`, `parseYear`, `requestJson`, `scoreSearchItem`, `search`, `sortSearchResults`, `toArray`, `uniqueStrings`
- getSettings: valid
- Live `search("One Piece")`: results (30 results)
  - `GET https://api.mangaflix.net/v1/search/mangas?query=One%20Piece&selected_language=pt-br` → 200
