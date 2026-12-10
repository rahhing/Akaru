# MangaFire (`mangafire`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: no results |
| Payload SHA-256 | `8bd869cd78e69a5e1cc127ce6476e090e275f1ee5bdff59740ed97fe7d20ad71` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Buffer`, `LoadDoc`, `Map`, `Uint8Array`, `encodeURIComponent`, `fetch`
- Host API paths: `Buffer.from`
- Provider methods: `add8`, `atob`, `btoa`, `extractLanguageCodes`, `fetchChaptersForLanguage`, `findChapterPages`, `findChapters`, `generate`, `getSettings`, `normalizeLanguageCode`, `rc4`, `rotl8`, `rotr8`, `search`, `sub8`, `textDecode`, `textEncode`, `transform`, `xor8`
- Placeholders: none
- Domains: `mangafire.to`

## Runtime verification

- Methods at runtime: `add8`, `atob`, `btoa`, `extractLanguageCodes`, `fetchChaptersForLanguage`, `findChapterPages`, `findChapters`, `generate`, `getSettings`, `normalizeLanguageCode`, `rc4`, `rotl8`, `rotr8`, `search`, `sub8`, `textDecode`, `textEncode`, `transform`, `xor8`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://mangafire.to/ajax/manga/search?keyword=One+Piece&vrf=5fcaUfZo7rW1-Z3vTEvXO5sJBfP2JOTM2NIVmfvFuGhYVi8cuolNJO9E-4Lp` → 200
