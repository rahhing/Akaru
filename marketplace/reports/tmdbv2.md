# TMDB V2 (`tmdbv2`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.1.6 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `74169ea2c7d4871c60639d0dc826a7ac653223d99089aaab1d9c6146885a86a1` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Boolean`, `Date`, `Error`, `Math`, `Number`, `Object`, `Promise`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_apiKey`, `_backdrop`, `_decodeId`, `_detailsToSeasonCards`, `_encodeId`, `_fallbackMetadata`, `_getDetails`, `_getMediaCache`, `_hasApiKey`, `_includeAdult`, `_language`, `_makeConfigRequiredCard`, `_movieDetailsToMetadata`, `_movieDetailsToStoredMedia`, `_originalTitleFromItem`, `_pad`, `_parseDate`, `_poster`, `_searchItemToStoredMedia`, `_searchMovieToStoredMedia`, `_setMediaCache`, `_siteUrl`, `_still`, `_titleFromItem`, `_tmdbGet`, `_toStatus`, `_truncate`, `_tvSeasonMedia`, `_tvSeasonToMetadata`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: `api-key`
- Domains: `api.themoviedb.org`, `image.tmdb.org`, `www.themoviedb.org`

## Runtime verification

- Methods at runtime: `_apiKey`, `_backdrop`, `_decodeId`, `_detailsToSeasonCards`, `_encodeId`, `_fallbackMetadata`, `_getDetails`, `_getMediaCache`, `_hasApiKey`, `_includeAdult`, `_language`, `_makeConfigRequiredCard`, `_movieDetailsToMetadata`, `_movieDetailsToStoredMedia`, `_originalTitleFromItem`, `_pad`, `_parseDate`, `_poster`, `_searchItemToStoredMedia`, `_searchMovieToStoredMedia`, `_setMediaCache`, `_siteUrl`, `_still`, `_titleFromItem`, `_tmdbGet`, `_toStatus`, `_truncate`, `_tvSeasonMedia`, `_tvSeasonToMetadata`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
