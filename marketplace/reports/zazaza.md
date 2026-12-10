# ZazaZa (`zazaza`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.5 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `0c5348e8b1c57d9ed3af101be1a94b4c6f6e5359f14f7de4472cb7c150aa9a57` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Boolean`, `Date`, `Infinity`, `JSON`, `LoadDoc`, `Map`, `Number`, `Object`, `Promise`, `String`, `URLSearchParams`, `arguments`, `decodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`
- Placeholders: none
- Domains: `b.zazaza.me`

## Runtime verification

- Methods at runtime: `apiHeaders`, `chapterSearchParams`, `chapterUrl`, `cleanChapterName`, `fetchHtml`, `findChapterPages`, `findChapters`, `getSettings`, `htmlHeaders`, `loadUserHash`, `parseChapterDate`, `parsePages`, `resolveUserHash`, `scanlatorFromTitle`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (50 results)
  - `GET https://b.zazaza.me/api/catalog/search?offset=0&sortType=RATING&q=One+Piece` → 200
