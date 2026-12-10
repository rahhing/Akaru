# GojoWtf (`gojowtf`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.4 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: request to https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999 failed: error sending request for url (https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999): client error (Connect): dns error: error resolving DNS: lookup of animetsu.net failed: failed to lookup address information: No address associated with hostname |
| Payload SHA-256 | `cb1d9714c7b2a19f6aa5f8860b4a3324e84bf681e6f82f062683da44e2902ed3` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `Map`, `Math`, `RegExp`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: `api`, `blobDomain`
- Domains: `backend.animetsu.to`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999 failed: error sending request for url (https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999): client error (Connect): dns error: error resolving DNS: lookup of animetsu.net failed: failed to lookup address information: No address associated with hostname)
  - `GET https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999` → failed: request to https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999 failed: error sending request for url (https://animetsu.net/v2/api/anime/search?query=One%20Piece&page=1&year=1999): client error (Connect): dns error: error resolving DNS: lookup of animetsu.net failed: failed to lookup address information: No address associated with hostname
