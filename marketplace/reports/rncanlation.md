# RNcanlation (`rncanlation`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `0314b2053e28c67414f740c37c5e2c412e774d0d178835b3d2f36be854db5e34` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `LoadDoc`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `formatChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `rncalation.online`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `formatChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://rncalation.online/search?q=One Piece` → 200
