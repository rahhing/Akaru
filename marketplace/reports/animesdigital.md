# Animes Digital (`animesdigital`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.6 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5500a0cd72be7ca69ae34d809f0bfa2bf7674a8ae6e83f6a9ddc1de37c9a7f1e` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `LoadDoc`, `Math`, `Number`, `Promise`, `Set`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `extractBlogger`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `itagQuality`, `search`
- Placeholders: none
- Domains: `animesdigital.org`, `www.blogger.com`

## Runtime verification

- Methods at runtime: `extractBlogger`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `itagQuality`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (4 results)
  - `GET https://animesdigital.org/?s=One%20Piece` → 200
