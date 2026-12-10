# AnimeAV1 (`animeav1`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.3.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `969cec9ff8f244fbb47ddebc5248f7129a7f39f8c8073f535f51919adb765d3b` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Boolean`, `CryptoJS`, `Date`, `Error`, `JSON`, `Number`, `Object`, `Promise`, `String`, `URLSearchParams`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `$store.get`, `$store.set`, `CryptoJS.AES`, `CryptoJS.AES.decrypt`, `CryptoJS.AES.encrypt`, `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.parse`, `CryptoJS.enc.Base64.stringify`, `CryptoJS.enc.Hex`, `CryptoJS.enc.Hex.parse`, `CryptoJS.enc.Hex.stringify`, `CryptoJS.enc.Latin1`, `CryptoJS.enc.Latin1.stringify`, `CryptoJS.enc.Utf8`, `CryptoJS.enc.Utf8.parse`, `CryptoJS.enc.Utf8.stringify`
- Provider methods: `_resolveRemixData`, `audioTracks`, `buildAnimeId`, `episodeEmbeds`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `hasDub`, `resolveServer`, `search`, `searchOnce`
- Placeholders: none
- Domains: `animeav1.com`, `edge1-frankfurt-sprintcdn.owphbf24.com`, `player.zilla-networks.com`, `www.mp4upload.com`

## Runtime verification

- Methods at runtime: `_resolveRemixData`, `audioTracks`, `buildAnimeId`, `episodeEmbeds`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `hasDub`, `resolveServer`, `search`, `searchOnce`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://animeav1.com/catalogo/__data.json?page=1&search=One+Piece` → 200
