# Anime Garden (`Anime-Garden`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `80bbe4dedf05816eceef4740dc6f01f29a3db8bc23e4ef63cf64cc2c37184116` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `Map`, `Math`, `Object`, `Set`, `String`, `URLSearchParams`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `buildMainQuery`, `coversEpisode`, `detectBatch`, `detectBestRelease`, `fetchResources`, `formatSize`, `getAltTitles`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `isAnimeCategory`, `isSingleRelease`, `looksLikeFullSeries`, `parseEpisodeNumber`, `parseEpisodeRange`, `parseResolution`, `parseTitle`, `resolveBgmTitles`, `search`, `searchAndCollect`, `selectBestTitle`, `smartSearch`, `toAnimeTorrent`
- Placeholders: none
- Domains: `api.animes.garden`, `api.bangumi.lol`, `api.bgm.tv`, `github.com`

## Runtime verification

- Methods at runtime: `buildMainQuery`, `coversEpisode`, `detectBatch`, `detectBestRelease`, `fetchResources`, `formatSize`, `getAltTitles`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `isAnimeCategory`, `isSingleRelease`, `looksLikeFullSeries`, `parseEpisodeNumber`, `parseEpisodeRange`, `parseResolution`, `parseTitle`, `resolveBgmTitles`, `search`, `searchAndCollect`, `selectBestTitle`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (196 results)
  - `GET https://api.animes.garden/resources?pageSize=50&page=1&search=One+Piece&tracker=true` → 200
  - `GET https://api.animes.garden/resources?pageSize=50&page=2&search=One+Piece&tracker=true` → 200
  - `GET https://api.animes.garden/resources?pageSize=50&page=3&search=One+Piece&tracker=true` → 200
  - `GET https://api.animes.garden/resources?pageSize=50&page=4&search=One+Piece&tracker=true` → 200
