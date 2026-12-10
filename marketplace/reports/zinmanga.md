# ZinManga (`zinmanga`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `03c4c250b68270c2dd2adacfce4f2db5a67dd1c79a07548afef86a79f813bba0` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `LoadDoc`, `Map`, `Number`, `Set`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getChapterNumber`, `getMangaId`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.zinmanga.net`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getChapterNumber`, `getMangaId`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (11 results)
  - `GET https://www.zinmanga.net/?s=One%20Piece&post_type=wp-manga&op=&author=&artist=&release=&adult=` → 200
