# AnimeUnion (`animeunion`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `097a3f11fcc9c31d18aa74eacd0523a3553023594838451b61f7b354ae63db12` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `Map`, `Math`, `Number`, `Object`, `Promise`, `Set`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animeunion.tv`, `api.animeunion.tv`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (103 results)
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=1` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=5` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=3` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=2` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=4` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=7` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=9` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=8` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=6` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=11` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=12` → 200
  - `GET https://api.animeunion.tv/api/v1/anime?q=One+Piece&limit=8&page=10` → 200
