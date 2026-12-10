# FR | Anime Ultra (`anime-ultra-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.5 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | requires-browser |
| Decision | excluded: compatibility level is requires-browser |
| Payload SHA-256 | `51d43d339d5c88d9d85f234bd58ce610ec34a6f014b9ec4cc1abc6a71f376516` |

## Findings

- drives a headless browser through ChromeDP
- references globals the host does not define: g

## Static analysis

- Host globals: `Array`, `ChromeDP`, `Date`, `Error`, `JSON`, `LoadDoc`, `Math`, `Promise`, `RegExp`, `Set`, `String`, `URL`, `URLSearchParams`, `console`, `fetch`, `g`, `parseInt`, `undefined`
- Host API paths: `ChromeDP.newBrowser`
- Provider methods: `HandleServerUrl`, `cosineSimilarity`, `extractScripts`, `findBestTitle`, `findEpisodeServer`, `findEpisodes`, `findMediaUrls`, `findSubtitles`, `generateQueryVariants`, `getSettings`, `getWordSimilarity`, `getWordVector`, `proxyFetch`, `scoreStringMatch`, `search`, `unpack`
- Placeholders: none
- Domains: `video.sibnet.ru`, `ww.animesultra.org`
