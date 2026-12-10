# AniMapper AnimeVietSub (`animapper-animevietsub`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: no results |
| Payload SHA-256 | `3c597c9a96bb687c0993e0b92c2eb78d538dff12aa4c42941917d28d0ec90175` |

## Findings

- no top-level `class Provider` found statically

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `Map`, `Math`, `Object`, `console`, `encodeURIComponent`, `fetch`, `globalThis`, `isNaN`, `parseInt`
- Host API paths: none
- Provider methods: none
- Placeholders: none
- Domains: `api.animapper.net`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://api.animapper.net/api/v1/metadata?id=21` → 200
