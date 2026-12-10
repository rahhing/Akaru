# AniStar (RU) (`anistar`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.3.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `dad4cf4cfaa4261b4af27abe67e2400c80dc888e821b516a61ec0d5425519df5` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `Math`, `Object`, `String`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `bestSimilarity`, `buildTitle`, `containsWords`, `decodeEntities`, `episodeList`, `findEpisodeServer`, `findEpisodes`, `fits`, `franchise`, `getSettings`, `getText`, `latinAliases`, `latinSynonyms`, `levenshtein`, `parsePlaylist`, `partNumbersOf`, `playerUrl`, `search`, `searchSite`, `seasonNumbersOf`, `similarity`, `titleSet`, `toSearchQuery`, `yearFits`
- Placeholders: none
- Domains: `anistar.org`, `graphql.anilist.co`

## Runtime verification

- Methods at runtime: `bestSimilarity`, `buildTitle`, `containsWords`, `decodeEntities`, `episodeList`, `findEpisodeServer`, `findEpisodes`, `fits`, `franchise`, `getSettings`, `getText`, `latinAliases`, `latinSynonyms`, `levenshtein`, `parsePlaylist`, `partNumbersOf`, `playerUrl`, `search`, `searchSite`, `seasonNumbersOf`, `similarity`, `titleSet`, `toSearchQuery`, `yearFits`
- getSettings: valid
- Live `search("One Piece")`: results (3 results)
  - `POST https://graphql.anilist.co` → 200
  - `POST https://anistar.org/index.php?do=search` → 200
  - `POST https://anistar.org/index.php?do=search` → 200
