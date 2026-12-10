# AniZone (`anizone`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: no results |
| Payload SHA-256 | `289376c583dad130d616bcee0a2e832e2a866060802fd6236e0b9b45e87431de` |

## Findings

None.

## Static analysis

- Host globals: `Boolean`, `Error`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `anizone.to`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://anizone.to/anime?search=One%20Piece` → 200
