# Goyabu (`goyabu-provider`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.8 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `4c76b08721db9461d4c7464edff343e381c551c9ce17d6e5a9206219700664cd` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `LoadDoc`, `Math`, `Number`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `extractBlogger`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `goyabu.io`, `www.blogger.com`

## Runtime verification

- Methods at runtime: `extractBlogger`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://goyabu.io/?s=One%20Piece` → 403, bot challenge
