# AniWorld (`aniworld`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.2.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `73b40c918018c5f34740511f32f82a69c3c24fd8a43c017a8c403a5f4b96e731` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Boolean`, `CryptoJS`, `Date`, `Error`, `JSON`, `Math`, `Number`, `Object`, `Promise`, `RegExp`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.parse`, `CryptoJS.enc.Latin1`, `CryptoJS.enc.Latin1.stringify`, `CryptoJS.enc.Utf8`, `CryptoJS.enc.Utf8.stringify`
- Provider methods: `aniZip`, `bareName`, `bareSeasonNumber`, `bestFilmUnit`, `collectNumbers`, `collectTitles`, `decodeEntities`, `detectSeason`, `dropNewerShows`, `episodeCount`, `episodeNumbers`, `episodeTitles`, `episodeUrl`, `escapeRegExp`, `expandShows`, `extractVoeSources`, `fetchText`, `filmEpisodeInSeason`, `filmList`, `filmName`, `filmPageTitle`, `filmRuns`, `findEpisodeServer`, `findEpisodes`, `findJsRedirect`, `findShows`, `findShowsForTitles`, `firstSeason`, `fitsTerm`, `getSettings`, `hasOwnName`, `isBlockPage`, `isLongRunner`, `keepFittingSeasons`, `kindTags`, `labelUnits`, `makeResult`, `manualEntries`, `manualFilmResult`, `matchFilms`, `nameFit`, `otherNames`, `otherSeasonIfFits`, `padBase64`, `parseFilmRow`, `parseHosterButtons`, `parseId`, `parseRange`, `partOfSeason`, `resolveVidmoly`, `resolveVoe`, `runningSpan`, `sameName`, `search`, `searchOnce`, `searchPageShows`, `searchTerm`, `seasonByEpisodeCount`, `seasonFits`, `seasonNumbers`, `seasonResults`, `seasonSpan`, `seasonStart`, `showBySlug`, `showList`, `showPath`, `showYear`, `siteFetch`, `slugOf`, `slugify`, `specialInSeasons`, `stripSeasonMarkers`, `suggestShows`, `suggestShowsUncached`, `tableRows`, `tableRowsByClass`, `tableRowsByText`, `taggedTitles`, `textNodes`, `titleFit`, `titleNumber`, `titleWords`, `unpackVoe`
- Placeholders: none
- Domains: `aniworld.to`, `api.ani.zip`, `graphql.anilist.co`, `vidmoly.net`

## Runtime verification

- Methods at runtime: `aniZip`, `bareName`, `bareSeasonNumber`, `bestFilmUnit`, `collectNumbers`, `collectTitles`, `decodeEntities`, `detectSeason`, `dropNewerShows`, `episodeCount`, `episodeNumbers`, `episodeTitles`, `episodeUrl`, `escapeRegExp`, `expandShows`, `extractVoeSources`, `fetchText`, `filmEpisodeInSeason`, `filmList`, `filmName`, `filmPageTitle`, `filmRuns`, `findEpisodeServer`, `findEpisodes`, `findJsRedirect`, `findShows`, `findShowsForTitles`, `firstSeason`, `fitsTerm`, `getSettings`, `hasOwnName`, `isBlockPage`, `isLongRunner`, `keepFittingSeasons`, `kindTags`, `labelUnits`, `makeResult`, `manualEntries`, `manualFilmResult`, `matchFilms`, `nameFit`, `otherNames`, `otherSeasonIfFits`, `padBase64`, `parseFilmRow`, `parseHosterButtons`, `parseId`, `parseRange`, `partOfSeason`, `resolveVidmoly`, `resolveVoe`, `runningSpan`, `sameName`, `search`, `searchOnce`, `searchPageShows`, `searchTerm`, `seasonByEpisodeCount`, `seasonFits`, `seasonNumbers`, `seasonResults`, `seasonSpan`, `seasonStart`, `showBySlug`, `showList`, `showPath`, `showYear`, `siteFetch`, `slugOf`, `slugify`, `specialInSeasons`, `stripSeasonMarkers`, `suggestShows`, `suggestShowsUncached`, `tableRows`, `tableRowsByClass`, `tableRowsByText`, `taggedTitles`, `textNodes`, `titleFit`, `titleNumber`, `titleWords`, `unpackVoe`
- getSettings: valid
- Live `search("One Piece")`: results (2 results)
  - `GET https://aniworld.to/api/search/suggest?term=One%20Piece` → 200
  - `GET https://aniworld.to/anime/one-piece` → 200
  - `GET https://aniworld.to/anime/one-piece-2025` → 200
  - `GET https://aniworld.to/anime/one-piece-log-fish-man-island-saga` → 200
