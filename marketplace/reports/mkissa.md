# MKissa (`mkissa`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 0.2.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `ee260108c13be1f409eb17e0b1bef11e1fb2743ca8fcd83199edb3904daff868` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `JSON`, `Math`, `Number`, `Object`, `String`, `decodeURIComponent`, `encodeURIComponent`, `escape`, `fetch`, `parseInt`, `unescape`
- Host API paths: none
- Provider methods: `bootstrap`, `constructor`, `entities`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `graphql`, `parseId`, `request`, `resolve`, `search`, `type`, `unpack`
- Placeholders: none
- Domains: `anime.nexus`, `api.mkissa.net`, `filelotion.fyi`, `mkissa.to`

## Runtime verification

- Methods at runtime: `bootstrap`, `entities`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `graphql`, `parseId`, `request`, `resolve`, `search`, `type`, `unpack`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `POST https://api.mkissa.net/api` → 200
  - `POST https://api.mkissa.net/api` → 200
