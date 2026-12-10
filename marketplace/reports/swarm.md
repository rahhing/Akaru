# Swarm (`swarm`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `e001abc73049dd93ee146f5dec43b2264b655ed48fd27b2be2aea8029af6fca9` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `Map`, `Number`, `String`, `URL`, `URLSearchParams`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `chapterURL`, `constructor`, `decodeFlightArray`, `fetchJSON`, `fetchText`, `findChapterPages`, `findChapters`, `getSettings`, `normalizeLanguage`, `requestHeaders`, `search`
- Placeholders: none
- Domains: `swarm.ws`

## Runtime verification

- Methods at runtime: `chapterURL`, `decodeFlightArray`, `fetchJSON`, `fetchText`, `findChapterPages`, `findChapters`, `getSettings`, `normalizeLanguage`, `requestHeaders`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (44 results)
  - `GET https://swarm.ws/api/comic/search?limit=50&offset=0&order=last_updated&title=One+Piece` → 200
