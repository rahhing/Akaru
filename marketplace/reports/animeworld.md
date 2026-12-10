# AnimeWorld (`animeworld`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `8a8d7a01f4d73e4e3ea1f0281677599f578ec98b417c4fdb445c38f64a3a8be4` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `LoadDoc`, `Math`, `Number`, `RegExp`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `_makeRequest`, `addSeasonWordToQuery`, `findEpisodeServer`, `findEpisodes`, `getConvertedIndex`, `getMp4Url`, `getSettings`, `normalizeQuery`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `www.animeworld.ac`

## Runtime verification

- Methods at runtime: `_makeRequest`, `addSeasonWordToQuery`, `findEpisodeServer`, `findEpisodes`, `getConvertedIndex`, `getMp4Url`, `getSettings`, `normalizeQuery`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `POST https://graphql.anilist.co` → 200
  - `GET https://www.animeworld.ac/filter?dub=0&sort=0&keyword=One%20Piece` → 200
