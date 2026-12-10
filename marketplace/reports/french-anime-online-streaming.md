# FR | French Anime (`french-anime-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.4 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: the site answered with a bot-protection challenge |
| Payload SHA-256 | `09bf5a55b744e98dfad6e3a017a13378ce8548561ac23789e7d2287c80814607` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `LoadDoc`, `Math`, `RegExp`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `HandleServerUrl`, `cosineSimilarity`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `getSettings`, `getWordSimilarity`, `getWordVector`, `parseMovieElement`, `scoreStringMatch`, `search`
- Placeholders: none
- Domains: `devstreaming-cdn.apple.com`, `french-anime.com`

## Runtime verification

- Methods at runtime: `HandleServerUrl`, `cosineSimilarity`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `getSettings`, `getWordSimilarity`, `getWordVector`, `parseMovieElement`, `scoreStringMatch`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `POST https://french-anime.com/&do=search&subaction=search&story=One%20Piece` → 403, bot challenge
  - `POST https://french-anime.com/&do=search&subaction=search&story=One` → 403, bot challenge
