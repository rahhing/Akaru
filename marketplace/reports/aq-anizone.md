# AniZone (`aq-anizone`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.45 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `14cce472f29828d188a9ae5cc060b1b12a3ac0b9f443a6304b8f4db345e624e5` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$scannerUtils`, `$store`, `Array`, `Boolean`, `Date`, `Error`, `JSON`, `Math`, `Object`, `RegExp`, `Set`, `String`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `$scannerUtils.buildSmartSearchTitles`, `$scannerUtils.findBestMatch`, `$scannerUtils.normalizeTitle`, `$store.get`, `$store.remove`, `$store.set`
- Provider methods: `addCards`, `addItemEps`, `audioOf`, `bestTitle`, `buildSubs`, `byPart`, `cardMax`, `cardYear`, `cfg`, `collectEps`, `decodeEntities`, `disambiguate`, `displayName`, `fail`, `findEpisodeServer`, `findEpisodes`, `firstWords`, `formatConflict`, `getSettings`, `guarded`, `hasEnglishAudio`, `isNonDialogue`, `itemsJson`, `langName`, `lev`, `lwSession`, `lwUpdate`, `matchTargets`, `net`, `norm`, `normTitle`, `parseItems`, `parsePlayer`, `partOf`, `pickBest`, `readCache`, `reportError`, `scoreTitles`, `search`, `searchQueries`, `shortId`, `simNorm`, `statedEpisodeCount`, `toInt`, `topOf`, `trackScore`, `trimToExisting`, `unescapeJs`, `walkPages`, `why`, `writeCache`, `yearOf`, `yearPenalty`
- Placeholders: none
- Domains: `anizone.to`

## Runtime verification

- Methods at runtime: `addCards`, `addItemEps`, `audioOf`, `bestTitle`, `buildSubs`, `byPart`, `cardMax`, `cardYear`, `cfg`, `collectEps`, `decodeEntities`, `disambiguate`, `displayName`, `fail`, `findEpisodeServer`, `findEpisodes`, `firstWords`, `formatConflict`, `getSettings`, `guarded`, `hasEnglishAudio`, `isNonDialogue`, `itemsJson`, `langName`, `lev`, `lwSession`, `lwUpdate`, `matchTargets`, `net`, `norm`, `normTitle`, `parseItems`, `parsePlayer`, `partOf`, `pickBest`, `readCache`, `reportError`, `scoreTitles`, `search`, `searchQueries`, `shortId`, `simNorm`, `statedEpisodeCount`, `toInt`, `topOf`, `trackScore`, `trimToExisting`, `unescapeJs`, `walkPages`, `why`, `writeCache`, `yearOf`, `yearPenalty`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://anizone.to/anime?search=One%20Piece` → 200
