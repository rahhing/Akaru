# MediocreScan (`mediocrescan`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.9 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `ee2062359691c769314eb9db057bd3d133a6d89e28cf2d0cd2208ea321b80719` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Date`, `Error`, `JSON`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `apiFetch`, `authenticate`, `currentApiHost`, `findChapterPages`, `findChapters`, `getMelhorTitulo`, `getSettings`, `search`
- Placeholders: `email`, `password`
- Domains: `back.mediocrescan.com`, `back2.mediocrescan.com`, `cdn.mediocrescan.com`, `mediocrescan.com`

## Runtime verification

- Methods at runtime: `apiFetch`, `authenticate`, `currentApiHost`, `findChapterPages`, `findChapters`, `getMelhorTitulo`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
