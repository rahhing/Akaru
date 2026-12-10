# AniTVPlus (`animetvplus`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `134166da8618d33ded949c49622b09e0a1d5399959a1f0edeadd19013fcec185` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Number`, `Object`, `RegExp`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `decodeAstroValue`, `decodeHtmlEntities`, `extractInitialCard`, `extractUqloadSubtitles`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `languageCode`, `resolveSubtitleUrl`, `resolveUqloadPlaylist`, `search`, `unpackDeanEdwards`
- Placeholders: none
- Domains: `animetvplus.xyz`, `embed.animetvplus.site`, `search.animetvplus.site`

## Runtime verification

- Methods at runtime: `decodeAstroValue`, `decodeHtmlEntities`, `extractInitialCard`, `extractUqloadSubtitles`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `languageCode`, `resolveSubtitleUrl`, `resolveUqloadPlaylist`, `search`, `unpackDeanEdwards`
- getSettings: valid
- Live `search("One Piece")`: results (10 results)
  - `GET https://search.animetvplus.site/v1/search?q=One%20Piece&offset=0&limit=20` → 200
