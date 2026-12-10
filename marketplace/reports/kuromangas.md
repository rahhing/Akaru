# Kuro Mangas (`kuromangas`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.11 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `9be864239726aa771112f1c9dc43a156dfe35ad8ec99cb2a74fa75f50c05c9e8` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `DataView`, `Date`, `Int32Array`, `JSON`, `Math`, `Object`, `Set`, `String`, `Uint8Array`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `decryptResponse`, `derivePassword`, `fetchApi`, `findChapterPages`, `findChapters`, `getEncKey`, `getHeader`, `getSettings`, `login`, `requestAPI`, `search`
- Placeholders: `email`, `password`
- Domains: `cdn.kuromangas.com`, `kuromangas.com`

## Runtime verification

- Methods at runtime: `decryptResponse`, `derivePassword`, `fetchApi`, `findChapterPages`, `findChapters`, `getEncKey`, `getHeader`, `getSettings`, `login`, `requestAPI`, `search`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
