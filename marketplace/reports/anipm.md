# AniPM (`anipm`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5517da8e684edee26ee2236ec73042ca8ccc4eb96e56ffda5e7a62203a85fc67` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Error`, `Number`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `undefined`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `embed.settlar.io`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (45 results)
  - `GET https://ani.pm/api/anime/search?q=One%20Piece` → 200
