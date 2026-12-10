# AnimeSalt (`animesalt`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `c8c15a124dd9c83de50d6f4f5ec13fe192373cd5f24bb444cafa5072266904f7` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `Infinity`, `Map`, `RegExp`, `Set`, `String`, `URL`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `_absoluteUrl`, `_cleanUrl`, `_episodeId`, `_episodeMode`, `_extractAsCdnSubtitles`, `_extractIframeUrls`, `_extractSeasons`, `_fetchSeriesSeasons`, `_findEpisodeServer`, `_htmlDecode`, `_idFromUrl`, `_inferPartNumber`, `_inferSeasonNumber`, `_isAsCdnPlayer`, `_mapSubtitles`, `_normalizeUrl`, `_orderedCandidates`, `_originOf`, `_pageTitle`, `_parseMode`, `_playerName`, `_resolveAsCdn`, `_resolveMegaPlay`, `_resolvePlayer`, `_siteHeaders`, `_stripTags`, `_subtitleLanguage`, `_subtitleUrl`, `_userAgent`, `_validateSources`, `_videoType`, `_withMode`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animesalt.cx`

## Runtime verification

- Methods at runtime: `_absoluteUrl`, `_cleanUrl`, `_episodeId`, `_episodeMode`, `_extractAsCdnSubtitles`, `_extractIframeUrls`, `_extractSeasons`, `_fetchSeriesSeasons`, `_findEpisodeServer`, `_htmlDecode`, `_idFromUrl`, `_inferPartNumber`, `_inferSeasonNumber`, `_isAsCdnPlayer`, `_mapSubtitles`, `_normalizeUrl`, `_orderedCandidates`, `_originOf`, `_pageTitle`, `_parseMode`, `_playerName`, `_resolveAsCdn`, `_resolveMegaPlay`, `_resolvePlayer`, `_siteHeaders`, `_stripTags`, `_subtitleLanguage`, `_subtitleUrl`, `_userAgent`, `_validateSources`, `_videoType`, `_withMode`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (27 results)
  - `GET https://animesalt.cx/?s=One%20Piece` → 200
  - `GET https://animesalt.cx/series/lego-one-piece/` → 200
  - `GET https://animesalt.cx/series/one-piece-live-action/` → 200
  - `GET https://animesalt.cx/series/one-piece/` → 200
  - `GET https://animesalt.cx/series/sword-art-online/` → 200
