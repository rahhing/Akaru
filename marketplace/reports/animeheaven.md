# AnimeHeaven (`animeheaven`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.6 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `3d35e9b056291df2aa9e809031714577e982490a062b859052a29bf396239394` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `Number`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animeheaven.me`, `ax.animeheaven.me`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (4 results)
  - `GET https://animeheaven.me/search.php?s=One%20Piece` → 200
