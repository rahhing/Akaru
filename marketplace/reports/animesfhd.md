# AnimesFHD (`animesfhd`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: Error: AnimesFHD: HTTP 403 |
| Payload SHA-256 | `1f657052c4bb0943f0f604d1b8f0b14f54c87a7ee9cd00d16012f23fbbdaa9ef` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Boolean`, `Date`, `Error`, `Map`, `Math`, `Number`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `absolute`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `header`, `request`, `search`, `seriesDetail`, `videoType`
- Placeholders: none
- Domains: `animesfhd.net`

## Runtime verification

- Methods at runtime: `absolute`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `header`, `request`, `search`, `seriesDetail`, `videoType`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; Error: AnimesFHD: HTTP 403)
  - `GET https://animesfhd.net/api/series?pagination=1&page=1&per_page=24&q=One%20Piece` → 403, bot challenge
