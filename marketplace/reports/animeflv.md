# AnimeFLV (`animeflv`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: POST https://www4.animeflv.net/api/animes/search answered 522 |
| Payload SHA-256 | `6e986e30268ae365f47b9574925798512b3d2ae1a8db03a6a26a7829d6e9e991` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `Object`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.yourupload.com`, `www4.animeflv.net`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; POST https://www4.animeflv.net/api/animes/search answered 522)
  - `POST https://www4.animeflv.net/api/animes/search` → 522
