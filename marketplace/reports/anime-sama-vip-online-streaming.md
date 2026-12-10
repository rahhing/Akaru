# FR | Anime-Sama VIP (`anime-sama-vip-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: GET https://v11.anime-sama.vip/index.php?do=search&subaction=search&story=One%20Piece answered 404 |
| Payload SHA-256 | `780e89df875d7bd4f0d86c1e1f42a253e84455a364dd499e81a4ff243222fa9a` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Infinity`, `LoadDoc`, `Math`, `RegExp`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `isNaN`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `HandleServerUrl`, `cosineSimilarity`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `getSettings`, `getWordSimilarity`, `getWordVector`, `scoreStringMatch`, `search`
- Placeholders: none
- Domains: `v11.anime-sama.vip`

## Runtime verification

- Methods at runtime: `HandleServerUrl`, `cosineSimilarity`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `getSettings`, `getWordSimilarity`, `getWordVector`, `scoreStringMatch`, `search`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; GET https://v11.anime-sama.vip/index.php?do=search&subaction=search&story=One%20Piece answered 404)
  - `GET https://v11.anime-sama.vip/index.php?do=search&subaction=search&story=One%20Piece` → 404
