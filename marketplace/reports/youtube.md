# YouTube (`youtube`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check was not run |
| Payload SHA-256 | `ea53df5b996ec615c9432d390a513298b4d0b2b440e640a18cfa4dfd51c2b917` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Boolean`, `Date`, `Error`, `JSON`, `Math`, `Number`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_bestThumbnail`, `_decode`, `_dedupeVideos`, `_extractJsonObjects`, `_fallbackThumbnails`, `_fetchJson`, `_fetchText`, `_formatNumber`, `_getMediaCache`, `_getPopularVideos`, `_getVideo`, `_getVideoFromOEmbed`, `_getYouTubeId`, `_instance`, `_normalizeInvidiousSearchItem`, `_normalizePipedSearchItem`, `_normalizeUrl`, `_numericId`, `_pad`, `_parseDurationText`, `_parseViewCount`, `_publishedToDate`, `_readBalancedObject`, `_searchEverywhere`, `_searchInvidious`, `_searchPiped`, `_searchYouTubeHtml`, `_setMediaCache`, `_textFromRuns`, `_trimSlash`, `_truncate`, `_uniqueStrings`, `_videoToStoredMedia`, `_youtubeRendererToVideo`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: none
- Domains: `i.ytimg.com`, `inv.nadeko.net`, `inv.tux.pizza`, `invidious.nerdvpn.de`, `invidious.privacyredirect.com`, `iv.ggtyler.dev`, `m.youtube.com`, `pipedapi-libre.kavin.rocks`, `pipedapi.adminforge.de`, `pipedapi.kavin.rocks`, `pipedapi.syncpundit.io`, `www.youtube.com`, `yewtu.be`

## Runtime verification

- Methods at runtime: `_bestThumbnail`, `_decode`, `_dedupeVideos`, `_extractJsonObjects`, `_fallbackThumbnails`, `_fetchJson`, `_fetchText`, `_formatNumber`, `_getMediaCache`, `_getPopularVideos`, `_getVideo`, `_getVideoFromOEmbed`, `_getYouTubeId`, `_instance`, `_normalizeInvidiousSearchItem`, `_normalizePipedSearchItem`, `_normalizeUrl`, `_numericId`, `_pad`, `_parseDurationText`, `_parseViewCount`, `_publishedToDate`, `_readBalancedObject`, `_searchEverywhere`, `_searchInvidious`, `_searchPiped`, `_searchYouTubeHtml`, `_setMediaCache`, `_textFromRuns`, `_trimSlash`, `_truncate`, `_uniqueStrings`, `_videoToStoredMedia`, `_youtubeRendererToVideo`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
