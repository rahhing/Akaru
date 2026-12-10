# AniDream (`anidream`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: request to https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece failed: error sending request for url (https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece): client error (Connect): dns error: error resolving DNS: lookup of common.anidream.cc failed: failed to lookup address information: Name or service not known |
| Payload SHA-256 | `003c94154ec832bc739740d3f2d1dfc2e6a06453637cffdc3b6639d33ff887d1` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `parseSubtitles`, `search`
- Placeholders: none
- Domains: `anidream.cc`, `common.anidream.cc`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `parseSubtitles`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece failed: error sending request for url (https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece): client error (Connect): dns error: error resolving DNS: lookup of common.anidream.cc failed: failed to lookup address information: Name or service not known)
  - `GET https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece` → failed: request to https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece failed: error sending request for url (https://common.anidream.cc/v1/search?pageSize=8&query=One%20Piece): client error (Connect): dns error: error resolving DNS: lookup of common.anidream.cc failed: failed to lookup address information: Name or service not known
