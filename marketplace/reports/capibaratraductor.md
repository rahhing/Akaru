# CapibaraTraductor (`capibaratraductor`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `f6b50b75cd7f9793bf792a44e1ccde86247d6e524c9695091978cce1deee2dfc` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `JSON`, `Math`, `Object`, `RegExp`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `_decodeBase64`, `_decodePageUrl`, `_decodeReaderUrl`, `_decodeSymbols`, `_deserializeAstroValue`, `_fetchChaptersFromHtml`, `_findChaptersInObj`, `_hash`, `_insertedPages`, `_mix`, `_pageSeed`, `_random`, `_readerBytes`, `_readerKey`, `_unwrapReaderPage`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `capibaratraductor.com`

## Runtime verification

- Methods at runtime: `_decodeBase64`, `_decodePageUrl`, `_decodeReaderUrl`, `_decodeSymbols`, `_deserializeAstroValue`, `_fetchChaptersFromHtml`, `_findChaptersInObj`, `_hash`, `_insertedPages`, `_mix`, `_pageSeed`, `_random`, `_readerBytes`, `_readerKey`, `_unwrapReaderPage`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://capibaratraductor.com/api/manga-custom?page=1&limit=24&order=latest&nsfw=false&search=One%20Piece` → 200
