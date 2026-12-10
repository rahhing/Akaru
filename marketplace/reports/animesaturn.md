# AnimeSaturn (`animesaturn`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5cef465865e9528f6df21a04b69aff099058b48e1b4072b4d26ee6e9dedf403a` |

## Findings

None.

## Static analysis

- Host globals: `CryptoJS`, `Error`, `Function`, `JSON`, `LoadDoc`, `Math`, `Number`, `RegExp`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.parse`
- Provider methods: `decodeUrl`, `findEpisodeServer`, `findEpisodes`, `getPlaylistToken`, `getSettings`, `scrapeMainDomain`, `search`
- Placeholders: none
- Domains: `www.animesaturn.net`

## Runtime verification

- Methods at runtime: `decodeUrl`, `findEpisodeServer`, `findEpisodes`, `getPlaylistToken`, `getSettings`, `scrapeMainDomain`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://www.animesaturn.net/filter?key=One%20Piece` → 200
  - `GET https://www.animesaturn.net/filter/2?key=` → 200
