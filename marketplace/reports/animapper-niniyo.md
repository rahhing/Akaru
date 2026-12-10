# AniMapper Niniyo (`animapper-niniyo`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: no results |
| Payload SHA-256 | `cb0f52fac2c08e44547ce7b30df5fcab68a3fc79da0e0567e03f42d5bd69e8d9` |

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
