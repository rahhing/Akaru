# PornHub (18+) (`pornhub`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `98b88768156a8d0f9b3b8b81e27cbe3c179b517a4110257e1742b66338ba5dc8` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Boolean`, `Date`, `Error`, `JSON`, `Math`, `Number`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_baseUrl`, `_decode`, `_dedupeVideos`, `_extractScriptJsonLd`, `_fetchText`, `_findNearbyThumbnail`, `_flattenJsonLd`, `_getMediaCache`, `_getPopularVideos`, `_getPornhubId`, `_getVideoFromPage`, `_jsonLdAuthor`, `_jsonLdToVideo`, `_match`, `_normalizeUrl`, `_numericId`, `_pad`, `_parseDate`, `_parseIsoDuration`, `_parseJsonLdList`, `_parseJsonLdVideo`, `_parseSearchPage`, `_searchVideos`, `_setMediaCache`, `_stripTags`, `_trimSlash`, `_truncate`, `_videoToStoredMedia`, `_watchUrl`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: none
- Domains: `www.pornhub.com`

## Runtime verification

- Methods at runtime: `_baseUrl`, `_decode`, `_dedupeVideos`, `_extractScriptJsonLd`, `_fetchText`, `_findNearbyThumbnail`, `_flattenJsonLd`, `_getMediaCache`, `_getPopularVideos`, `_getPornhubId`, `_getVideoFromPage`, `_jsonLdAuthor`, `_jsonLdToVideo`, `_match`, `_normalizeUrl`, `_numericId`, `_pad`, `_parseDate`, `_parseIsoDuration`, `_parseJsonLdList`, `_parseJsonLdVideo`, `_parseSearchPage`, `_searchVideos`, `_setMediaCache`, `_stripTags`, `_trimSlash`, `_truncate`, `_videoToStoredMedia`, `_watchUrl`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
