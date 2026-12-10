# VidSrc (`vidsrc`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.6 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d4187219f3c1fd13a888aaa1874fee5614221c258acb00939d9c481e4b7e263e` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Buffer`, `Error`, `Math`, `Number`, `Object`, `Promise`, `Set`, `String`, `URL`, `Uint32Array`, `Uint8Array`, `encodeURIComponent`, `fetch`, `setTimeout`, `undefined`
- Host API paths: none
- Provider methods: `QR`, `base64ToBytes`, `chachaBlock`, `chachaXor`, `decodeUtf8`, `decryptUrls`, `determineSeason`, `fetchBytes`, `fetchToken`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `hasClientId`, `isMovieItem`, `levenshtein`, `mapSubtitles`, `metaFromEpisode`, `parseDataSegments`, `parseId`, `parseSeasonFromTitle`, `pickBest`, `readUleb`, `rotl`, `search`, `simklDetail`, `simklSearch`, `sleep`, `str`, `tmdbOf`, `vidsrcEps`, `vidsrcRequest`, `vidsrcRequestFull`, `vidsrcType`
- Placeholders: `simkl-client-id`
- Domains: `api.simkl.com`, `data.vidsrcme.ru`

## Runtime verification

- Methods at runtime: `QR`, `base64ToBytes`, `chachaBlock`, `chachaXor`, `decodeUtf8`, `decryptUrls`, `determineSeason`, `fetchBytes`, `fetchToken`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `hasClientId`, `isMovieItem`, `levenshtein`, `mapSubtitles`, `metaFromEpisode`, `parseDataSegments`, `parseId`, `parseSeasonFromTitle`, `pickBest`, `readUleb`, `rotl`, `search`, `simklDetail`, `simklSearch`, `sleep`, `str`, `tmdbOf`, `vidsrcEps`, `vidsrcRequest`, `vidsrcRequestFull`, `vidsrcType`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
