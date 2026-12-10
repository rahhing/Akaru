# RareAnime by Jae (`rareanime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 0.3.11 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `21e837515e6f4ac29cfb81d9713b5ec8915b23e7b1d9d98cbebf4f8220e2adc2` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `JSON`, `Math`, `Number`, `Object`, `Promise`, `RegExp`, `String`, `Uint8Array`, `console`, `decodeURIComponent`, `encodeURIComponent`, `parseInt`
- Host API paths: none
- Provider methods: `absoluteUrl`, `archiveEpisodes`, `archiveLinks`, `baseTitle`, `buildQueries`, `buildTargets`, `cleanEpisodeTitle`, `decodeHtml`, `decodeJuicy`, `decodeScriptUrl`, `episodePayload`, `episodesFromIndex`, `extractDirectMedia`, `extractEpisodeAnchors`, `extractEpisodes`, `extractFramesAndCandidates`, `extractLinks`, `extractSearchResults`, `findEpisodeServer`, `findEpisodes`, `findPageEpisodes`, `getSettings`, `isInsideTag`, `isMatchingInternalRedirect`, `isNoiseUrl`, `isUsefulLink`, `juicyBlob`, `languageNear`, `linksForBatchEpisode`, `manualRequest`, `mediaType`, `normalizeServerName`, `normalizeTitle`, `orderLinks`, `parseCollectionId`, `parseEpisodeCount`, `parseEpisodeId`, `parseSelectionId`, `partNumber`, `postContent`, `prequelEpisodeCount`, `queryParam`, `recoverEpisodeData`, `request`, `resolveArgon`, `resolveCodedew`, `resolveMedia`, `resolveStreamBeta`, `scoreCandidate`, `search`, `seasonNumber`, `slugTitle`, `stripTags`, `targetBaseFromPage`, `words`
- Placeholders: none
- Domains: `argon.razorshell.space`, `codedew.com`, `graphql.anilist.co`, `pixeldrain.net`, `www.rareanimes.mov`

## Runtime verification

- Methods at runtime: `absoluteUrl`, `archiveEpisodes`, `archiveLinks`, `baseTitle`, `buildQueries`, `buildTargets`, `cleanEpisodeTitle`, `decodeHtml`, `decodeJuicy`, `decodeScriptUrl`, `episodePayload`, `episodesFromIndex`, `extractDirectMedia`, `extractEpisodeAnchors`, `extractEpisodes`, `extractFramesAndCandidates`, `extractLinks`, `extractSearchResults`, `findEpisodeServer`, `findEpisodes`, `findPageEpisodes`, `getSettings`, `isInsideTag`, `isMatchingInternalRedirect`, `isNoiseUrl`, `isUsefulLink`, `juicyBlob`, `languageNear`, `linksForBatchEpisode`, `manualRequest`, `mediaType`, `normalizeServerName`, `normalizeTitle`, `orderLinks`, `parseCollectionId`, `parseEpisodeCount`, `parseEpisodeId`, `parseSelectionId`, `partNumber`, `postContent`, `prequelEpisodeCount`, `queryParam`, `recoverEpisodeData`, `request`, `resolveArgon`, `resolveCodedew`, `resolveMedia`, `resolveStreamBeta`, `scoreCandidate`, `search`, `seasonNumber`, `slugTitle`, `stripTags`, `targetBaseFromPage`, `words`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://www.rareanimes.mov/?s=One%20Piece` → 200
