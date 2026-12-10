# Hinata Soul (`hinatasoul-provider`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.8 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `b6b3fb87cb56ea5bdcab3853e06f870002fb1a1255b7039c590141392bcd8e98` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Date`, `Error`, `LoadDoc`, `Number`, `Set`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `fetchWithRetry`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `resolveMetaRefreshChain`, `search`
- Placeholders: none
- Domains: `ads.animeyabu.net`, `www.anitube.vip`, `www.hinatasoul.com`

## Runtime verification

- Methods at runtime: `fetchWithRetry`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `resolveMetaRefreshChain`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://www.hinatasoul.com/busca?busca=One%20Piece` → 403, bot challenge
