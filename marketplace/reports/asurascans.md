# AsuraScans (`asurascans`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.1.3 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `1f13c67af0066170409e1662e42903a2e40362ade6dd0abe5c9d0b02448afebe` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `JSON`, `RegExp`, `Set`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `_astroVal`, `_extractAstroProps`, `constructor`, `fetchWithHeaders`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `asurascans.com`, `www.asurascans.com`

## Runtime verification

- Methods at runtime: `_astroVal`, `_extractAstroProps`, `fetchWithHeaders`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://asurascans.com/browse?search=One%20Piece` → 200
