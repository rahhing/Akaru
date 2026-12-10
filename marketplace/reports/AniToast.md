# AniToast (`AniToast`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5cd5cfe768f60520fe9c96f30cfeb26486360cafd7640a8cd2d2ebf45f3c1997` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `CryptoJS`, `Date`, `Error`, `JSON`, `Math`, `Number`, `Object`, `RegExp`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `CryptoJS.AES`, `CryptoJS.AES.encrypt`, `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.parse`, `CryptoJS.enc.Hex`, `CryptoJS.enc.Hex.parse`, `CryptoJS.enc.Hex.stringify`, `CryptoJS.enc.Latin1`, `CryptoJS.enc.Latin1.stringify`, `CryptoJS.enc.Utf8`, `CryptoJS.enc.Utf8.stringify`
- Provider methods: `aesBlock`, `askPlayer`, `attribute`, `base64Hex`, `decodeVoe`, `decryptByse`, `embedForm`, `embedFromPlayer`, `embedFromTabs`, `episodeInGroup`, `episodeShowUrl`, `fetchPage`, `findEmbed`, `findEpisodeServer`, `findEpisodes`, `findMp4File`, `getPage`, `getSettings`, `hexText`, `innerPlayerPage`, `log`, `matches`, `nameFits`, `pageRedirect`, `pageTitle`, `parseEpisodeLabel`, `parseTabs`, `plainText`, `playerArea`, `playerLink`, `playerMessage`, `readPlayer`, `removedNotice`, `request`, `resolveByse`, `resolveDoodStream`, `resolveMp4Upload`, `resolveVidmoly`, `resolveVoe`, `search`, `showUrl`, `siteUrl`, `slug`, `source`, `typeOf`, `unescapeHtml`, `unpackPacked`, `voeData`, `warn`, `words`, `xorHex`
- Placeholders: none
- Domains: `voe.sx`, `www.animetoast.cc`, `www.mp4upload.com`

## Runtime verification

- Methods at runtime: `aesBlock`, `askPlayer`, `attribute`, `base64Hex`, `decodeVoe`, `decryptByse`, `embedForm`, `embedFromPlayer`, `embedFromTabs`, `episodeInGroup`, `episodeShowUrl`, `fetchPage`, `findEmbed`, `findEpisodeServer`, `findEpisodes`, `findMp4File`, `getPage`, `getSettings`, `hexText`, `innerPlayerPage`, `log`, `matches`, `nameFits`, `pageRedirect`, `pageTitle`, `parseEpisodeLabel`, `parseTabs`, `plainText`, `playerArea`, `playerLink`, `playerMessage`, `readPlayer`, `removedNotice`, `request`, `resolveByse`, `resolveDoodStream`, `resolveMp4Upload`, `resolveVidmoly`, `resolveVoe`, `search`, `showUrl`, `siteUrl`, `slug`, `source`, `typeOf`, `unescapeHtml`, `unpackPacked`, `voeData`, `warn`, `words`, `xorHex`
- getSettings: valid
- Live `search("One Piece")`: results (9 results)
  - `GET https://www.animetoast.cc/?s=One%20Piece` → 200
