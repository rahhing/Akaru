# Dattebayo BR (`dattebayobr-provider`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `c3f84e5692d95dfa942cd3c9af22e22bcef6dfcd9531af10204bc3bfb9715d3d` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `JSON`, `LoadDoc`, `Map`, `Number`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `ads.animeyabu.net`, `www.dattebayo-br.com`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://www.dattebayo-br.com/busca?busca=One%20Piece&page=1` → 403, bot challenge
