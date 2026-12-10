# HentaiSaturn (`hentaisaturn`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `2ebbffabb45f38c70a35478cd56846ceb49fdd08ddd43befb0031b5ba73b57ff` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `Math`, `RegExp`, `String`, `URL`, `Uint8Array`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `play.hentaisaturn.tv`, `www.hentaisaturn.tv`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; the extension reported: Error: No results found for: One Piece)
  - `POST https://graphql.anilist.co` → 200
  - `GET https://www.hentaisaturn.tv/filter?key=One%20Piece` → 200
