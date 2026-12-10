# MangaLib (`mangalib`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `4359a9709dac6204a0892ab76222178f63bc13149a2c8f3bd91b4a367643f179` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `JSON`, `Map`, `Number`, `Object`, `Promise`, `String`, `URLSearchParams`, `arguments`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `constructor`
- Placeholders: none
- Domains: `api.cdnlibs.org`, `mangalib.org`

## Runtime verification

- Methods at runtime: `fetchApi`, `findChapterPages`, `findChapters`, `getImgUrl`, `getSettings`, `loadImgUrl`, `search`, `toChapterDetails`
- getSettings: valid
- Live `search("One Piece")`: results (51 results)
  - `GET https://api.cdnlibs.org/api/manga?page=1&site_id%5B%5D=1&q=One+Piece` → 200
