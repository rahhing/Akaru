# JkAnime (`jkanime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `0b1ff59e2866f74a9de835d1617fe645ec84d2595d06a7ac70f036e8b72a1213` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `Math`, `Number`, `Object`, `Promise`, `RegExp`, `Set`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `_cleanId`, `_extractPlayerUrls`, `_resolveStream`, `_serverName`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `jkanime.net`

## Runtime verification

- Methods at runtime: `_cleanId`, `_extractPlayerUrls`, `_resolveStream`, `_serverName`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://jkanime.net/buscar/One%20Piece/` → 403, bot challenge
