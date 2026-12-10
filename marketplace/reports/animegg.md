# AnimeGG (`animegg`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as unreachable: request to https://www.animegg.org/search/?q=One%20Piece timed out |
| Payload SHA-256 | `ce22db09a72d81908fc14f35b271491bd7045020009af23863aec79f029e4127` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `RegExp`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.animegg.org`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://www.animegg.org/search/?q=One%20Piece timed out)
  - `GET https://www.animegg.org/search/?q=One%20Piece` → failed: request to https://www.animegg.org/search/?q=One%20Piece timed out
