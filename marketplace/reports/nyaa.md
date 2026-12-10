# Nyaa (`nyaa`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 2.1.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `3b554141d73053dfb7c148dfe9e1c61e6bb73315027c48c1f247e0af57310489` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `$scannerUtils`, `Boolean`, `Date`, `Error`, `LoadDoc`, `Map`, `Math`, `Promise`, `RegExp`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: `$habari.parse`, `$scannerUtils.buildPartQuery`, `$scannerUtils.buildSearchQuery`, `$scannerUtils.buildSeasonQuery`, `$scannerUtils.buildSmartSearchTitles`, `$scannerUtils.compareTitles`, `$scannerUtils.extractPartNumber`, `$scannerUtils.extractSeasonNumber`
- Provider methods: `buildBatchQueries`, `buildBatchTerms`, `buildEpisodeGroup`, `buildEpisodeQueries`, `buildExactTitleGroup`, `buildMovieQueries`, `buildSmartSearchQueries`, `buildURL`, `filterBatchResults`, `filterSmartResults`, `getBaseFranchiseTitles`, `getExpectedPart`, `getExpectedSeason`, `getLatest`, `getMediaMinDate`, `getMultiSeasonRange`, `getProviderSettings`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getTorrentPart`, `getTorrentSeason`, `isTorrentLikelyBatch`, `parseRSSFeed`, `search`, `smartSearch`, `toAnimeTorrent`, `torrentAfterDate`, `torrentContainsBatchKeywords`, `torrentContainsCompleteKeywords`, `torrentMatchesMedia`, `zeropad`
- Placeholders: none
- Domains: none

## Runtime verification

- Methods at runtime: `buildBatchQueries`, `buildBatchTerms`, `buildEpisodeGroup`, `buildEpisodeQueries`, `buildExactTitleGroup`, `buildMovieQueries`, `buildSmartSearchQueries`, `buildURL`, `filterBatchResults`, `filterSmartResults`, `getBaseFranchiseTitles`, `getExpectedPart`, `getExpectedSeason`, `getLatest`, `getMediaMinDate`, `getMultiSeasonRange`, `getProviderSettings`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getTorrentPart`, `getTorrentSeason`, `isTorrentLikelyBatch`, `parseRSSFeed`, `search`, `smartSearch`, `toAnimeTorrent`, `torrentAfterDate`, `torrentContainsBatchKeywords`, `torrentContainsCompleteKeywords`, `torrentMatchesMedia`, `zeropad`
- getSettings: valid
- Live `search("One Piece")`: results (75 results)
  - `GET https://nyaa.si/?page=rss&q=One%20Piece&c=1_2&f=0&s=seeders&o=desc` → 200
