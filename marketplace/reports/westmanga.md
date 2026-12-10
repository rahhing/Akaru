# WestManga (`westmanga`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `20876ad455c6bad63a35a9a87758ce39c4861c44fd79462b1342fbc78dc430c3` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `Number`, `Object`, `URLSearchParams`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `constructor`, `fetchApi`, `findChapterPages`, `findChapters`, `getSettings`, `getVisitToken`, `requestApi`, `search`
- Placeholders: none
- Domains: `v1.westmanga.my`

## Runtime verification

- Methods at runtime: `fetchApi`, `findChapterPages`, `findChapters`, `getSettings`, `getVisitToken`, `requestApi`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (20 results)
  - `GET https://v1.westmanga.my/api/visit-token` → 200
  - `GET https://v1.westmanga.my/api/contents?page=1&per_page=20&type=Comic&q=One+Piece` → 200
