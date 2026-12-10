# AnimeSama (Manga) (`animesamamanga`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 2.2.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `b7777f79460e38549a76de52911b6bd05dc4e05df797bc96de6a0b88e2164d34` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Object`, `Promise`, `Set`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getHeaders`, `getSettings`, `getWorkTitle`, `parseSearchResults`, `search`
- Placeholders: none
- Domains: `anime-sama.to`, `raw.githubusercontent.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getHeaders`, `getSettings`, `getWorkTitle`, `parseSearchResults`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `POST https://anime-sama.to/template-php/defaut/fetch.php` → 200
