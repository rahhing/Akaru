# KickAssAnime (`aq-kickassanime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 0.1.6 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `873375a95c3b3b6f1135650abe03bd927e0a55dc897374258b7872811194f977` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$scannerUtils`, `$store`, `Array`, `Date`, `Error`, `JSON`, `LoadDoc`, `Math`, `Number`, `Set`, `String`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `$scannerUtils.buildSmartSearchTitles`, `$scannerUtils.findBestMatch`, `$scannerUtils.normalizeTitle`, `$store.get`, `$store.remove`, `$store.set`
- Provider methods: `addCards`, `astro`, `bestTitle`, `buildSubs`, `byPart`, `byStartDate`, `cardMax`, `cardYear`, `cfg`, `disambiguate`, `displayName`, `epNumber`, `episodeDetail`, `episodesUrl`, `fail`, `findEpisodeServer`, `findEpisodes`, `firstEpisodePlays`, `firstWords`, `fixUrl`, `formatConflict`, `getSettings`, `guarded`, `isNonDialogue`, `json`, `langName`, `lev`, `localeOf`, `matchTargets`, `norm`, `normTitle`, `parseCards`, `parsePlayer`, `partOf`, `pickBest`, `playable`, `readCache`, `reportError`, `scoreTitles`, `search`, `searchQueries`, `shownTitle`, `simNorm`, `slugFor`, `streamable`, `subCode`, `toInt`, `trackScore`, `writeCache`, `yearOf`, `yearPenalty`
- Placeholders: none
- Domains: `kaa.lt`

## Runtime verification

- Methods at runtime: `addCards`, `astro`, `bestTitle`, `buildSubs`, `byPart`, `byStartDate`, `cardMax`, `cardYear`, `cfg`, `disambiguate`, `displayName`, `epNumber`, `episodeDetail`, `episodesUrl`, `fail`, `findEpisodeServer`, `findEpisodes`, `firstEpisodePlays`, `firstWords`, `fixUrl`, `formatConflict`, `getSettings`, `guarded`, `isNonDialogue`, `json`, `langName`, `lev`, `localeOf`, `matchTargets`, `norm`, `normTitle`, `parseCards`, `parsePlayer`, `partOf`, `pickBest`, `playable`, `readCache`, `reportError`, `scoreTitles`, `search`, `searchQueries`, `shownTitle`, `simNorm`, `slugFor`, `streamable`, `subCode`, `toInt`, `trackScore`, `writeCache`, `yearOf`, `yearPenalty`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `POST https://kaa.lt/api/fsearch` → 200
  - `GET https://kaa.lt/api/show/one-piece-0948` → 200
