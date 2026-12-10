# MH Scans (`mh-scans`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.1.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d5236c60eb31ad6181e83c053dcc8edb4e2ed1bcc4ff00c1639a2917df2b0dda` |

## Findings

None.

## Static analysis

- Host globals: `FormData`, `LoadDoc`, `Object`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getReadingPageHtml`, `getSettings`, `search`
- Placeholders: none
- Domains: `mhscans.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getReadingPageHtml`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://mhscans.com/?s=One%20Piece&post_type=wp-manga` → 200
