# MangaDex (`mangadex-source`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bdad53639e88d5ca370327ba4e56d871cb7aa1ce0afe5d11662e328dd4106655` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Boolean`, `Date`, `Error`, `Math`, `Object`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `getManga`, `getMangaDetails`, `getSettings`, `listManga`, `parseDate`, `uuidToNumber`
- Placeholders: none
- Domains: `api.mangadex.org`, `mangadex.org`, `uploads.mangadex.org`

## Runtime verification

- Methods at runtime: `getManga`, `getMangaDetails`, `getSettings`, `listManga`, `parseDate`, `uuidToNumber`
- getSettings: valid
