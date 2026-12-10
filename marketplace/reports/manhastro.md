# Manhastro (`manhastro`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `66ebce6f0dcea72645338a4c91111b7a9db4bd833efe66a92ae1c8c7b6d0a019` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `JSON`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `cleanJsonResponse`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `api2.manhastro.net`, `manhastro.net`

## Runtime verification

- Methods at runtime: `cleanJsonResponse`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (28 results)
  - `GET https://api2.manhastro.net/dados?nome=One%20Piece` → 200
