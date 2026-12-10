# TMDB (`tmdb`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `c6f2e574eec55a6439943ee26eadcb46f606833929a30bf123150cddb12a36c4` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Boolean`, `Date`, `Error`, `Math`, `Number`, `Object`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_apiKey`, `_backdrop`, `_decodeId`, `_detailsToStoredMedia`, `_encodeId`, `_fallbackMetadata`, `_getDetails`, `_getMediaCache`, `_hasApiKey`, `_includeAdult`, `_language`, `_makeConfigRequiredCard`, `_movieDetailsToMetadata`, `_originalTitleFromItem`, `_pad`, `_parseDate`, `_poster`, `_searchItemToStoredMedia`, `_setMediaCache`, `_siteUrl`, `_still`, `_titleFromItem`, `_tmdbGet`, `_toStatus`, `_truncate`, `_tvDetailsToMetadata`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: `api-key`
- Domains: `api.themoviedb.org`, `image.tmdb.org`, `www.themoviedb.org`

## Runtime verification

- Methods at runtime: `_apiKey`, `_backdrop`, `_decodeId`, `_detailsToStoredMedia`, `_encodeId`, `_fallbackMetadata`, `_getDetails`, `_getMediaCache`, `_hasApiKey`, `_includeAdult`, `_language`, `_makeConfigRequiredCard`, `_movieDetailsToMetadata`, `_originalTitleFromItem`, `_pad`, `_parseDate`, `_poster`, `_searchItemToStoredMedia`, `_setMediaCache`, `_siteUrl`, `_still`, `_titleFromItem`, `_tmdbGet`, `_toStatus`, `_truncate`, `_tvDetailsToMetadata`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
