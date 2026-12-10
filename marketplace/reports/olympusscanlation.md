# Olympus Scanlation (`olympusscanlation`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.2.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `56a300e12fdb7f2de5e083348c1ab61215af24c0e7581db080742b990ed1af8f` |

## Findings

None.

## Static analysis

- Host globals: `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `formatUrl`, `getChapter`, `getChapterList`, `getRealSerieId`, `getSearchSerie`, `getSerie`, `getSeriesList`, `getSettings`, `loadUrls`, `search`
- Placeholders: `webUrl`
- Domains: `olympusbiblioteca.com`, `panel.olympusbiblioteca.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `formatUrl`, `getChapter`, `getChapterList`, `getRealSerieId`, `getSearchSerie`, `getSerie`, `getSeriesList`, `getSettings`, `loadUrls`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://olympusxyz.com/api/series/list` → 200
