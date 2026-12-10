# AnimeTosho (NEW) (`animetosho-new`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 2.5.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `352ae9a3693c159f082d22f39c2b86bf9fd31e85af20bb18b26fe2fc1f6b6866` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `Array`, `Boolean`, `Date`, `Error`, `JSON`, `Map`, `Math`, `Number`, `Object`, `Promise`, `RegExp`, `Set`, `String`, `SyntaxError`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: `$habari.parse`
- Provider methods: `buildApiUrl`, `buildEpisodeString`, `buildSmartSearchFallbackQueries`, `buildSmartSearchQueries`, `buildTitleAlternatives`, `buildTitleString`, `bytesToHuman`, `extractSeasonNumber`, `fetchSmartSearchQuery`, `fetchTorrents`, `fetchTorrentsPaginated`, `formatQuality`, `getAllTitles`, `getBatchSearchOrder`, `getEpisodeRanges`, `getFallbackJsonFeedUrl`, `getJsonFeedUrl`, `getLatest`, `getLatestTorrentsOrder`, `getMaxPages`, `getSearchOrder`, `getSettings`, `getSingleEpisodeSearchOrder`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getUserOrderPreference`, `hasSingleEpisodeMarker`, `isBatchCandidate`, `isBatchTorrent`, `isQueryTooLongError`, `normalizeFeedUrl`, `normalizeTorrentTitle`, `sanitizeTitle`, `search`, `searchByAID`, `searchByEID`, `smartSearch`, `smartSearchBatch`, `smartSearchSingleEpisode`, `titleGroup`, `toAnimeTorrent`, `torrentSliceToAnimeTorrentSlice`, `zeropad`
- Placeholders: none
- Domains: `feed.animetosho.net`

## Runtime verification

- Methods at runtime: `buildApiUrl`, `buildEpisodeString`, `buildSmartSearchFallbackQueries`, `buildSmartSearchQueries`, `buildTitleAlternatives`, `buildTitleString`, `bytesToHuman`, `extractSeasonNumber`, `fetchSmartSearchQuery`, `fetchTorrents`, `fetchTorrentsPaginated`, `formatQuality`, `getAllTitles`, `getBatchSearchOrder`, `getEpisodeRanges`, `getFallbackJsonFeedUrl`, `getJsonFeedUrl`, `getLatest`, `getLatestTorrentsOrder`, `getMaxPages`, `getSearchOrder`, `getSettings`, `getSingleEpisodeSearchOrder`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getUserOrderPreference`, `hasSingleEpisodeMarker`, `isBatchCandidate`, `isBatchTorrent`, `isQueryTooLongError`, `normalizeFeedUrl`, `normalizeTorrentTitle`, `sanitizeTitle`, `search`, `searchByAID`, `searchByEID`, `smartSearch`, `smartSearchBatch`, `smartSearchSingleEpisode`, `titleGroup`, `toAnimeTorrent`, `torrentSliceToAnimeTorrentSlice`, `zeropad`
- getSettings: valid
- Live `search("One Piece")`: results (300 results)
  - `GET https://feed.animetosho.net/feed/json?cat=2020&q=One%20Piece&limit=100&order=size-d&page=1` → 200
  - `GET https://feed.animetosho.net/feed/json?cat=2020&q=One%20Piece&limit=100&order=size-d&page=2` → 200
  - `GET https://feed.animetosho.net/feed/json?cat=2020&q=One%20Piece&limit=100&order=size-d&page=3` → 200
