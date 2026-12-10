# Torrentio (`torrentio`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 0.1.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bf00f85782bd552060ea4ced2475fc31f40a98f1c47450616357f0c0e92bfcc3` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Error`, `Math`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `base`, `fetchForMedia`, `fetchStreams`, `getConfigSegment`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `imdbMovieUrl`, `imdbSeriesUrl`, `isMovieOrSingle`, `movieUrl`, `resolveIds`, `search`, `seriesUrl`, `smartSearch`, `streamToTorrent`
- Placeholders: none
- Domains: `arm.haglund.dev`, `relations.yuna.moe`, `torrentio.strem.fun`

## Runtime verification

- Methods at runtime: `base`, `fetchForMedia`, `fetchStreams`, `getConfigSegment`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `imdbMovieUrl`, `imdbSeriesUrl`, `isMovieOrSingle`, `movieUrl`, `resolveIds`, `search`, `seriesUrl`, `smartSearch`, `streamToTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (51 results)
  - `GET https://arm.haglund.dev/api/v2/ids?source=anilist&id=21` → 200
  - `GET https://torrentio.strem.fun/sort=qualitysize%7Cqualityfilter=cam,scr,unknown/stream/series/kitsu:12:1.json` → 200
