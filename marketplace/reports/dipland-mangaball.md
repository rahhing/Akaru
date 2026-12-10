# MangaBall (`dipland-mangaball`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 2.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `b0f91837bc9d54634381dc92fdae0ce084dff2689f6ee68f48ced814005749e7` |

## Findings

None.

## Static analysis

- Host globals: `URLSearchParams`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `api.mangaball.com`, `mangaball.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (28 results)
  - `GET https://mangaball.com/api/v1/title/search-advanced?keyword=One+Piece&sort_by=lastupdate&sort_order=desc&adult_mode=all&tag_mode=AND&limit=28` → 200
