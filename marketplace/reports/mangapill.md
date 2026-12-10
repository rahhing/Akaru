# Mangapill (`mangapill`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `db5b1064b0eef048d13e6264756d75e5543e77b8634a3665403675b252ea0722` |

## Findings

None.

## Static analysis

- Host globals: `LoadDoc`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `mangapill.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (50 results)
  - `GET https://mangapill.com/search?q=One%20Piece` → 200
