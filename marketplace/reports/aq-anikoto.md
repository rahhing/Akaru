# Anikoto (`aq-anikoto`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.4.16 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d0459c23927b9cb1f836557b45aa5a64dc37ff1888b23183ca7be4a097192938` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$scannerUtils`, `$store`, `$toBytes`, `Array`, `Boolean`, `CryptoJS`, `Date`, `Error`, `JSON`, `LoadDoc`, `Math`, `Number`, `Object`, `String`, `Uint8Array`, `encodeURIComponent`, `fetch`, `isNaN`, `parseInt`, `undefined`
- Host API paths: `$scannerUtils.buildSmartSearchTitles`, `$scannerUtils.normalizeTitle`, `$store.get`, `$store.remove`, `$store.set`, `CryptoJS.AES`, `CryptoJS.AES.decrypt`, `CryptoJS.enc`, `CryptoJS.enc.Utf8`
- Provider methods: `absoluteUrl`, `ajaxHeaders`, `alCount`, `alignSubtitleHost`, `applySeasonWindow`, `baseTitle`, `bodyIsSitePage`, `buildSubtitles`, `candidateBases`, `cdnHosts`, `cfg`, `cleanLabel`, `collectServers`, `dataIdIn`, `decodeEnc`, `discoverSourcePaths`, `dominantMatch`, `embedAudioOf`, `embedScripts`, `fail`, `fetchPlaylist`, `fetchRetry`, `fetchSources`, `filterBySeason`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `guarded`, `hostOf`, `invalidateBase`, `isChallengeResponse`, `isEnglish`, `isNonDialogue`, `isPlayable`, `knownKeys`, `lev`, `mpHas`, `mpLast`, `mpUrl`, `normBase`, `normTitle`, `originOf`, `outOfTime`, `parseJson`, `parseSearchInto`, `plain`, `playableOnKnownHost`, `preferByEvidence`, `readCache`, `rememberBase`, `rememberCdnHost`, `reportError`, `resolveServer`, `resultListIsEmpty`, `sameShow`, `scanEncKeys`, `search`, `searchQueries`, `seriesUrl`, `serverListDoc`, `simNorm`, `solverClearance`, `solverEnabled`, `solverEndpoint`, `sourcePaths`, `splitMeta`, `timeLeft`, `titleNums`, `trackScore`, `tryKeys`, `trySourcePath`, `uniq`, `variantLevelUrls`, `why`, `withClearance`, `withMeta`, `wordDice`, `writeCache`
- Placeholders: none
- Domains: `anikoto.cz`, `anikoto.me`, `anikoto.net`, `anikototv.se`, `anikototv.to`, `graphql.anilist.co`, `megaplay.buzz`, `vidtube.site`

## Runtime verification

- Methods at runtime: `absoluteUrl`, `ajaxHeaders`, `alCount`, `alignSubtitleHost`, `applySeasonWindow`, `baseTitle`, `bodyIsSitePage`, `buildSubtitles`, `candidateBases`, `cdnHosts`, `cfg`, `cleanLabel`, `collectServers`, `dataIdIn`, `decodeEnc`, `discoverSourcePaths`, `dominantMatch`, `embedAudioOf`, `embedScripts`, `fail`, `fetchPlaylist`, `fetchRetry`, `fetchSources`, `filterBySeason`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `guarded`, `hostOf`, `invalidateBase`, `isChallengeResponse`, `isEnglish`, `isNonDialogue`, `isPlayable`, `knownKeys`, `lev`, `mpHas`, `mpLast`, `mpUrl`, `normBase`, `normTitle`, `originOf`, `outOfTime`, `parseJson`, `parseSearchInto`, `plain`, `playableOnKnownHost`, `preferByEvidence`, `readCache`, `rememberBase`, `rememberCdnHost`, `reportError`, `resolveServer`, `resultListIsEmpty`, `sameShow`, `scanEncKeys`, `search`, `searchQueries`, `seriesUrl`, `serverListDoc`, `simNorm`, `solverClearance`, `solverEnabled`, `solverEndpoint`, `sourcePaths`, `splitMeta`, `timeLeft`, `titleNums`, `trackScore`, `tryKeys`, `trySourcePath`, `uniq`, `variantLevelUrls`, `why`, `withClearance`, `withMeta`, `wordDice`, `writeCache`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://megaplay.buzz/stream/ani/21/1/sub` → 200
