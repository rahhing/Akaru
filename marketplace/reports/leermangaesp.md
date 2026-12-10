# MangaLect (`leermangaesp`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 2.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `7b97727131068f489b0b6981a5b4e02dbf40c1b61a3c6948d65f38f31731acf3` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Number`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `_chapterIdFromUrl`, `_chapterUrlFromId`, `_cleanText`, `_dateToIso`, `_decodeHtml`, `_extractChapterNumber`, `_extractMoreLink`, `_htmlHeaders`, `_imageHeaders`, `_originFromUrl`, `_parseChapters`, `_slugFromId`, `_toAbsoluteUrl`, `_toNumber`, `_trimNumeric`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `mangalect.org`

## Runtime verification

- Methods at runtime: `_chapterIdFromUrl`, `_chapterUrlFromId`, `_cleanText`, `_dateToIso`, `_decodeHtml`, `_extractChapterNumber`, `_extractMoreLink`, `_htmlHeaders`, `_imageHeaders`, `_originFromUrl`, `_parseChapters`, `_slugFromId`, `_toAbsoluteUrl`, `_toNumber`, `_trimNumeric`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (24 results)
  - `GET https://mangalect.org/api/buscar_mangas/?query=One%20Piece&page=1&page_size=24` → 200
