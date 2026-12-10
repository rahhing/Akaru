# Torrentio V2 (`torrentiov2`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 2.3.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `0f4648fe7fc13537d31f5b770ef868ae7c15c8ce11c3f029abf823a6bf58e130` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Array`, `Error`, `Math`, `Number`, `Object`, `Promise`, `RegExp`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`, `setTimeout`, `undefined`
- Host API paths: none
- Provider methods: `base`, `estimateBatchSizes`, `fetchForMedia`, `fetchStreams`, `getConfigSegment`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `imdbMovieUrl`, `imdbSeriesUrl`, `isMovieOrSingle`, `movieUrl`, `parseQueryTitle`, `resolveIds`, `resolveQueryToIds`, `resolveViaTmdb`, `search`, `seriesUrl`, `smartSearch`, `streamToTorrent`, `tmdbIdToImdb`, `tmdbKey`
- Placeholders: none
- Domains: `api.themoviedb.org`, `arm.haglund.dev`, `query.wikidata.org`, `relations.yuna.moe`, `torrentio.strem.fun`

## Runtime verification

- Methods at runtime: `base`, `estimateBatchSizes`, `fetchForMedia`, `fetchStreams`, `getConfigSegment`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `imdbMovieUrl`, `imdbSeriesUrl`, `isMovieOrSingle`, `movieUrl`, `parseQueryTitle`, `resolveIds`, `resolveQueryToIds`, `resolveViaTmdb`, `search`, `seriesUrl`, `smartSearch`, `streamToTorrent`, `tmdbIdToImdb`, `tmdbKey`
- getSettings: valid
- Live `search("One Piece")`: results (59 results)
  - `GET https://arm.haglund.dev/api/v2/ids?source=anilist&id=21` → 200
  - `GET https://relations.yuna.moe/api/ids?source=anilist&id=21` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:1.json` → 200
  - `GET https://torrentio.strem.fun/stream/movie/kitsu:12.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:2.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:1.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:3.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:4.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:5.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:6.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:7.json` → 200
  - `GET https://torrentio.strem.fun/stream/series/kitsu:12:11.json` → 200
