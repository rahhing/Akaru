# MangaBaka (`mangabaka`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `61c94266f62eeada64aa6a58eeb138e2c612ae90e75826a5429c8a6075aa3448` |

## Findings

None.

## Static analysis

- Host globals: `Math`, `Number`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `getManga`, `getMangaDetails`, `getSettings`, `listManga`, `mapMangaFormat`, `mapStatus`
- Placeholders: none
- Domains: `api.mangabaka.dev`

## Runtime verification

- Methods at runtime: `getManga`, `getMangaDetails`, `getSettings`, `listManga`, `mapMangaFormat`, `mapStatus`
- getSettings: valid
