# ComicVine (`comicvine`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.3.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d7e4fa6fdf600cf8de20398462c07357d555f8993361f678ed3d0a75a64e5ded` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Error`, `Map`, `Math`, `Number`, `Object`, `Promise`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_apiGet`, `_apiKey`, `_cleanHtml`, `_decodeId`, `_encodeId`, `_getCharacters`, `_getDetailsCache`, `_getMediaCache`, `_getRecommendations`, `_getRelations`, `_hasApiKey`, `_isFiniteMedia`, `_isMangaLike`, `_normalizeAliases`, `_setDetailsCache`, `_setMediaCache`, `_startDate`, `_topCharacterName`, `_volumeToMedia`, `_westernOnly`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: `api-key`, `western-only`
- Domains: `comicvine.gamespot.com`

## Runtime verification

- Methods at runtime: `_apiGet`, `_apiKey`, `_cleanHtml`, `_decodeId`, `_encodeId`, `_getCharacters`, `_getDetailsCache`, `_getMediaCache`, `_getRecommendations`, `_getRelations`, `_hasApiKey`, `_isFiniteMedia`, `_isMangaLike`, `_normalizeAliases`, `_setDetailsCache`, `_setMediaCache`, `_startDate`, `_topCharacterName`, `_volumeToMedia`, `_westernOnly`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
