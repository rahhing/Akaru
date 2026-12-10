# KickAssAnime (`kaa`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.8 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d4893968da819a3053e834a8947ecab5833e0eee7a732d17ffabc095cd5bd118` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `Number`, `Promise`, `console`, `fetch`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `kaa.lt`, `kaa.to`, `krussdomi.com`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (36 results)
  - `POST https://kaa.lt/api/fsearch` → 200
