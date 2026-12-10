# EN | Oppai Stream (18+) (`oppai-stream-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: no results |
| Payload SHA-256 | `eb9c6f8b5003983c5c7499d4789fbce873e7684e131c7f443f063de0d4a43b36` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `LoadDoc`, `Math`, `RegExp`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `HandleServerUrl`, `cosineSimilarity`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `findSubtitles`, `getSettings`, `getWordSimilarity`, `getWordVector`, `scoreStringMatch`, `search`
- Placeholders: none
- Domains: `oppai.stream`

## Runtime verification

- Methods at runtime: `HandleServerUrl`, `cosineSimilarity`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `findSubtitles`, `getSettings`, `getWordSimilarity`, `getWordVector`, `scoreStringMatch`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://oppai.stream/actions/search.php?order=recent&page=1&limit=35&genres=&blacklist=&studio=&ibt=0&swa=1&text=One%20Piece` → 200
  - `GET https://oppai.stream/actions/search.php?order=recent&page=1&limit=35&genres=&blacklist=&studio=&ibt=0&swa=1&text=One` → 200
