# HentaiWorld (`hentaiworld`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `81b48705da903f087bca75428f5f2cee51c3eb90cca966be17ee941d18e4df36` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `LoadDoc`, `Math`, `Number`, `RegExp`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `_makeRequest`, `addSeasonWordToQuery`, `findEpisodeServer`, `findEpisodes`, `getMp4Url`, `getSettings`, `normalizeQuery`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `www.hentaiworld.me`

## Runtime verification

- Methods at runtime: `_makeRequest`, `addSeasonWordToQuery`, `findEpisodeServer`, `findEpisodes`, `getMp4Url`, `getSettings`, `normalizeQuery`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; the extension reported: Error: No results found)
  - `POST https://graphql.anilist.co` → 404
  - `GET https://www.hentaiworld.me/archive?search=One%20Piece` → 200
