# MangaTaro (`mangataro`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as http-error: POST https://mangataro.org/auth/search answered 504 |
| Payload SHA-256 | `ca90f8f80b1d2a6975285c0063882cb97ad09d187343932e79a0373f46b273ea` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `$toBytes`, `Array`, `Date`, `JSON`, `LoadDoc`, `Math`, `Number`, `Set`, `String`, `URLSearchParams`, `arguments`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`
- Placeholders: none
- Domains: `mangataro.org`

## Runtime verification

- Methods at runtime: `chapterListUrl`, `fetchChapterPage`, `findChapterPages`, `findChapters`, `getSettings`, `headers`, `requestChapterPage`, `search`, `toChapterDetails`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; POST https://mangataro.org/auth/search answered 504)
  - `POST https://mangataro.org/auth/search` → 504
