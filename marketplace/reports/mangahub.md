# MangaHub (`mangahub`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bb4f308fbe1f94dcf1491b80c5533317983ad74980ded692d9311f8527149115` |

## Findings

None.

## Static analysis

- Host globals: `LoadDoc`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `mangahub.ru`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (15 results)
  - `GET https://mangahub.ru/search?query=One%20Piece` → 200
