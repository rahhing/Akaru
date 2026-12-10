# Baozi Manhua (`baozimh-manga-provider`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `dc5e5ca50c12af65988315866b7a04728a865764980844a10e75cf4a954d112b` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Error`, `Math`, `String`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `constructor`, `decodeHtml`, `fetchHtml`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `cn.bzmanga.com`

## Runtime verification

- Methods at runtime: `decodeHtml`, `fetchHtml`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (3 results)
  - `GET https://cn.bzmanga.com/search?q=One%20Piece` → 200
