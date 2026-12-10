# Animetosho (`animetosho`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: request to https://feed.animetosho.org/json?q=One%20Piece failed: error sending request for url (https://feed.animetosho.org/json?q=One%20Piece): client error (Connect): dns error: error resolving DNS: lookup of feed.animetosho.org failed: failed to lookup address information: Name or service not known |
| Payload SHA-256 | `1a5c64ab9d9d83e736222c9f896c0053b490937dac38e3d15dca0ac3b8bf15c6` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `Boolean`, `Date`, `Error`, `Map`, `Math`, `Promise`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: `$habari.parse`
- Provider methods: `buildBatchGroup`, `buildEpisodeString`, `buildSmartSearchQueries`, `buildTitleString`, `bytesToHuman`, `extractSeasonNumber`, `fetchTorrents`, `formatQuality`, `getAllTitles`, `getJsonFeedUrl`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `sanitizeTitle`, `search`, `searchByAID`, `searchByEID`, `smartSearch`, `smartSearchBatch`, `smartSearchSingleEpisode`, `toAnimeTorrent`, `torrentSliceToAnimeTorrentSlice`, `zeropad`
- Placeholders: none
- Domains: `feed.animetosho.org`

## Runtime verification

- Methods at runtime: `buildBatchGroup`, `buildEpisodeString`, `buildSmartSearchQueries`, `buildTitleString`, `bytesToHuman`, `extractSeasonNumber`, `fetchTorrents`, `formatQuality`, `getAllTitles`, `getJsonFeedUrl`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `sanitizeTitle`, `search`, `searchByAID`, `searchByEID`, `smartSearch`, `smartSearchBatch`, `smartSearchSingleEpisode`, `toAnimeTorrent`, `torrentSliceToAnimeTorrentSlice`, `zeropad`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://feed.animetosho.org/json?q=One%20Piece failed: error sending request for url (https://feed.animetosho.org/json?q=One%20Piece): client error (Connect): dns error: error resolving DNS: lookup of feed.animetosho.org failed: failed to lookup address information: Name or service not known)
  - `GET https://feed.animetosho.org/json?q=One%20Piece` → failed: request to https://feed.animetosho.org/json?q=One%20Piece failed: error sending request for url (https://feed.animetosho.org/json?q=One%20Piece): client error (Connect): dns error: error resolving DNS: lookup of feed.animetosho.org failed: failed to lookup address information: Name or service not known
