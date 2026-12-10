# MangaBats (`mangabats`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.2.3 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `188397f8e18d5f3b79c773ecd155436cdc7513e4e37189347a1963cafc641653` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `findChaptersAlternative`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.mangabats.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `findChaptersAlternative`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (20 results)
  - `GET https://www.mangabats.com/search/story/One_Piece` → 200
