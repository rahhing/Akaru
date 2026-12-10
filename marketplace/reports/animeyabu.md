# Anime Yabu (`animeyabu`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.4 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `9cc6883b1d7259b42ac206797674dd03cac3e23030cde376608daff085331192` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Date`, `Error`, `LoadDoc`, `Number`, `Set`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `fetchWithRetry`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `resolveMetaRefreshChain`, `search`
- Placeholders: none
- Domains: `ads.animeyabu.net`, `www.animeyabu.org`, `www.anitube.vip`

## Runtime verification

- Methods at runtime: `fetchWithRetry`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `resolveMetaRefreshChain`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://www.animeyabu.org/busca?busca=One%20Piece` → 403, bot challenge
