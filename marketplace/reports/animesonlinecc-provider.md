# AnimesOnlineCC (`animesonlinecc-provider`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.4 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `4225258dab87a368bdd1cc2d91cf97a2be63dca7400b557a3ab996d5ca1cdb26` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `LoadDoc`, `Math`, `Number`, `Set`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `extractBlogger`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animesonlinecc.to`, `www.blogger.com`

## Runtime verification

- Methods at runtime: `extractBlogger`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://animesonlinecc.to/?s=One%20Piece` → 403, bot challenge
