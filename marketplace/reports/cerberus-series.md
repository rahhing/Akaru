# Cerberus Series (LegionScans) (`cerberus-series`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `7303776d4e8801d803fa0ebe62a68f592ae05c4b1c1ee60fb7f5e44a99706446` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `FormData`, `JSON`, `LoadDoc`, `Math`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `legionscans.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `POST https://legionscans.com/wp/wp-admin/admin-ajax.php` → 200
