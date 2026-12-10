# Top Animes (`topanimes`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.6 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `56945644b654ebd42c448ad7f16adb7a1af2eaf798641ab0baee6eae5bc8a5ee` |

## Findings

None.

## Static analysis

- Host globals: `JSON`, `LoadDoc`, `Math`, `Number`, `RegExp`, `String`, `URL`, `atob`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `extractMixDrop`, `extractStreamTape`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`, `unpackJS`
- Placeholders: none
- Domains: `mixdrop.co`, `streamtape.com`, `topanimes.net`

## Runtime verification

- Methods at runtime: `extractMixDrop`, `extractStreamTape`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`, `unpackJS`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://topanimes.net/?s=One%20Piece` → 403, bot challenge
