# Nartag (Discontinued) (`nartag`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.1.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `69385ff775d87f8a3680de1c7b4e4d6477e9eeb621fd49f62fe63b3c9e952e71` |

## Findings

None.

## Static analysis

- Host globals: `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `nartag.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://nartag.com/?s=One%20Piece&post_type=wp-manga` → 200
