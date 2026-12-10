# Olympus Biblioteca (`olympusbiblioteca`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `e28aeb20a099454ca9f733d818572312f114f481446c2459e167ab5d6e6926be` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `String`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `fetchWithHeaders`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `dashboard.olympusbiblioteca.com`, `olympusbiblioteca.com`

## Runtime verification

- Methods at runtime: `fetchWithHeaders`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://olympusbiblioteca.com/api/series/list` → 200
