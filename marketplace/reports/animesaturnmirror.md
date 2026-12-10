# AnimeSaturn (Mirror) (`animesaturnmirror`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `1d3c67586821135c8307618a8c7b531a49d787794f07bd11d46e7f2fd58712f3` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `LoadDoc`, `String`, `URL`, `encodeURIComponent`, `fetch`, `isNaN`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animesaturn.ro`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (10 results)
  - `GET https://animesaturn.ro/?s=One%20Piece` → 200
