# Latanime (`latanime-online-provider`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 0.1.11 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d45a1632455c3aeaa06a93634cba7b52e69738cd8ba139632eaa393e70e9a569` |

## Findings

- references globals the host does not define: crypto

## Static analysis

- Host globals: `$scannerUtils`, `$store`, `Array`, `Boolean`, `CryptoJS`, `Date`, `JSON`, `Map`, `Math`, `Object`, `Promise`, `RegExp`, `Set`, `String`, `TextDecoder`, `URL`, `Uint8Array`, `atob`, `crypto`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `$scannerUtils.compareTitles`, `$scannerUtils.extractSeasonNumber`, `$store.get`, `$store.has`, `$store.set`, `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.parse`, `CryptoJS.enc.Utf8`, `CryptoJS.enc.Utf8.stringify`, `crypto.getRandomValues`, `crypto.subtle`, `crypto.subtle.decrypt`, `crypto.subtle.importKey`
- Provider methods: `_absoluteUrl`, `_animeIdFromUrl`, `_base64UrlDecode`, `_candidateServers`, `_canonicalServerName`, `_combineKeyParts`, `_decodeBase64`, `_decryptFilemoonPlayback`, `_deobfuscateVoeJson`, `_doodRandomSuffix`, `_episodeManifest`, `_extractPlayerUrls`, `_extractStreamFromHtml`, `_extractVoeStream`, `_fetchSearchCandidates`, `_fetchText`, `_filemoonVideoCode`, `_fixObfuscatedStreamUrl`, `_headers`, `_isDirectStreamUrl`, `_isDoodEmbedUrl`, `_isFilemoonEmbedUrl`, `_isOkRuEmbedUrl`, `_isUqloadEmbedUrl`, `_isValidHttpUrl`, `_isVoeBaitUrl`, `_loadOkRuMetadata`, `_lookupPlayerUrl`, `_normalizePlayerUrl`, `_okRuHeaders`, `_origin`, `_parseOkRuMetadata`, `_parseSearchCardBadge`, `_parseSearchResults`, `_parseSeriesDetailsLabel`, `_parseTitle`, `_playbackHeaders`, `_probeServer`, `_readStreamCache`, `_resolveDoodStream`, `_resolveFilemoonStream`, `_resolveOkRuStream`, `_resolveStream`, `_runPool`, `_serverName`, `_sourceFromOkRuMetadata`, `_sourceFromStreamUrl`, `_streamCacheKey`, `_toArrayBuffer`, `_tryDedicatedResolvers`, `_unescapeHtmlEntities`, `_unpackCompactPackerScript`, `_unpackPacker`, `_uqloadMirrorUrls`, `_voeMirrorUrl`, `_writeStreamCache`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `latanime.org`

## Runtime verification

- Methods at runtime: `_absoluteUrl`, `_animeIdFromUrl`, `_base64UrlDecode`, `_candidateServers`, `_canonicalServerName`, `_combineKeyParts`, `_decodeBase64`, `_decryptFilemoonPlayback`, `_deobfuscateVoeJson`, `_doodRandomSuffix`, `_episodeManifest`, `_extractPlayerUrls`, `_extractStreamFromHtml`, `_extractVoeStream`, `_fetchSearchCandidates`, `_fetchText`, `_filemoonVideoCode`, `_fixObfuscatedStreamUrl`, `_headers`, `_isDirectStreamUrl`, `_isDoodEmbedUrl`, `_isFilemoonEmbedUrl`, `_isOkRuEmbedUrl`, `_isUqloadEmbedUrl`, `_isValidHttpUrl`, `_isVoeBaitUrl`, `_loadOkRuMetadata`, `_lookupPlayerUrl`, `_normalizePlayerUrl`, `_okRuHeaders`, `_origin`, `_parseOkRuMetadata`, `_parseSearchCardBadge`, `_parseSearchResults`, `_parseSeriesDetailsLabel`, `_parseTitle`, `_playbackHeaders`, `_probeServer`, `_readStreamCache`, `_resolveDoodStream`, `_resolveFilemoonStream`, `_resolveOkRuStream`, `_resolveStream`, `_runPool`, `_serverName`, `_sourceFromOkRuMetadata`, `_sourceFromStreamUrl`, `_streamCacheKey`, `_toArrayBuffer`, `_tryDedicatedResolvers`, `_unescapeHtmlEntities`, `_unpackCompactPackerScript`, `_unpackPacker`, `_uqloadMirrorUrls`, `_voeMirrorUrl`, `_writeStreamCache`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://latanime.org/buscar?q=One%20Piece` → 200
