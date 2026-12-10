# SlashLib (`slashlib`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `e5d1eef93633341452489a01f62d4494ec1dc2da9fc8439f3ba10b73c7192ee2` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `JSON`, `Map`, `Number`, `Object`, `Promise`, `String`, `URLSearchParams`, `arguments`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `constructor`
- Placeholders: none
- Domains: `api.cdnlibs.org`, `hapi.hentaicdn.org`, `v2.shlib.life`

## Runtime verification

- Methods at runtime: `fetchApi`, `findChapterPages`, `findChapters`, `getImgUrl`, `getSettings`, `loadImgUrl`, `search`, `toChapterDetails`
- getSettings: valid
- Live `search("One Piece")`: results (3 results)
  - `GET https://hapi.hentaicdn.org/api/manga?page=1&site_id%5B%5D=2&q=One+Piece` → 200
