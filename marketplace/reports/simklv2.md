# Simkl V2 (`simklv2`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 2.5.5 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bbe76834f966a068c8923e7cfea3f477cf20f83ddee11bc50a566682473defc7` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Date`, `Error`, `LoadDoc`, `Math`, `Number`, `Object`, `Promise`, `Set`, `String`, `encodeURIComponent`, `fetch`, `isNaN`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `airStatus`, `bool`, `buildMovieMetadata`, `buildRankings`, `buildRecommendations`, `buildRelations`, `buildSeasonMetadata`, `buildSeasonRelations`, `buildStudios`, `buildUrl`, `decodeId`, `detailEndpoint`, `encodeId`, `episodeCount`, `format`, `get`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getCharacters`, `getCharactersFromTMDB`, `getDetail`, `getManga`, `getMangaDetails`, `getSettings`, `hasClientId`, `hasTmdbKey`, `hashCode`, `headers`, `idOf`, `itemToCards`, `itemsToMedia`, `listAnime`, `listManga`, `makeConfigRequiredCard`, `meanScore`, `mergeRelationEdges`, `num`, `parseDate`, `parsePeople`, `parseSimklUrl`, `posterUrl`, `posterUrlBanner`, `pushMedia`, `relInfo`, `relationToBase`, `relationTypeOf`, `seasonInfo`, `siteUrlOf`, `str`, `strArray`, `titleOf`, `tmdbImage`, `toALBaseAnime`, `toIdMap`, `trailerOf`, `typeOf`
- Placeholders: `access-token`, `client-id`, `hide-anime`, `tmdb-api-key`
- Domains: `api.simkl.com`, `api.themoviedb.org`, `image.tmdb.org`, `img.youtube.com`, `simkl.com`, `simkl.in`

## Runtime verification

- Methods at runtime: `airStatus`, `bool`, `buildMovieMetadata`, `buildRankings`, `buildRecommendations`, `buildRelations`, `buildSeasonMetadata`, `buildSeasonRelations`, `buildStudios`, `buildUrl`, `decodeId`, `detailEndpoint`, `encodeId`, `episodeCount`, `format`, `get`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getCharacters`, `getCharactersFromTMDB`, `getDetail`, `getManga`, `getMangaDetails`, `getSettings`, `hasClientId`, `hasTmdbKey`, `hashCode`, `headers`, `idOf`, `itemToCards`, `itemsToMedia`, `listAnime`, `listManga`, `makeConfigRequiredCard`, `meanScore`, `mergeRelationEdges`, `num`, `parseDate`, `parsePeople`, `parseSimklUrl`, `posterUrl`, `posterUrlBanner`, `pushMedia`, `relInfo`, `relationToBase`, `relationTypeOf`, `seasonInfo`, `siteUrlOf`, `str`, `strArray`, `titleOf`, `tmdbImage`, `toALBaseAnime`, `toIdMap`, `trailerOf`, `typeOf`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
