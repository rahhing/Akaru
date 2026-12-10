# MangaOni (`mangaoni`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `2b066bff180770323c6bc9d63af0d9b5a2c0b1ee4685c7e9d3e3f94c287fe173` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `JSON`, `Number`, `Set`, `String`, `atob`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `_decodeBase64`, `_decodeHtml`, `_extractChapterNumber`, `_extractUnicap`, `_splitChapterId`, `_splitMangaId`, `_toNumericChapter`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `manga-oni.com`

## Runtime verification

- Methods at runtime: `_decodeBase64`, `_decodeHtml`, `_extractChapterNumber`, `_extractUnicap`, `_splitChapterId`, `_splitMangaId`, `_toNumericChapter`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://manga-oni.com/buscar/?q=One%20Piece` → 403, bot challenge
