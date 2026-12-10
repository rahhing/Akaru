# Mikan Project (`mikan-project`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | javascript |
| Version | 1.1.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `0348d4a36ab391eabac33722fd21a89dc48895ca351d98635f5dd054d3bd8b0b` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `$torrentUtils`, `Date`, `Error`, `Math`, `Object`, `Promise`, `RegExp`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: `$habari.parse`, `$torrentUtils.getMagnetLinkFromTorrentData`
- Provider methods: `_applyResolution`, `_buildSmartSearchQueries`, `_bytesToHuman`, `_coversEpisode`, `_detectAudio`, `_detectSubtitles`, `_extract`, `_extractAttr`, `_fetchRSS`, `_filterBestReleases`, `_isBatchName`, `_isFullSeriesPack`, `_isSingleRelease`, `_matchEpisodeNumber`, `_parseRSS`, `_populateMagnetLinks`, `_resolveBgmTitles`, `_resolveMagnetFromDetailPage`, `_resolveMagnetFromTorrent`, `_sanitizeTitle`, `_searchByQuery`, `_searchByTitles`, `_stripCDATA`, `_toAnimeTorrent`, `_zeropad`, `constructor`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- Placeholders: none
- Domains: `api.bangumi.lol`, `api.bgm.tv`, `github.com`, `mikanani.kas.pub`, `mikanime.tv`

## Runtime verification

- Methods at runtime: `_applyResolution`, `_buildSmartSearchQueries`, `_bytesToHuman`, `_coversEpisode`, `_detectAudio`, `_detectSubtitles`, `_extract`, `_extractAttr`, `_fetchRSS`, `_filterBestReleases`, `_isBatchName`, `_isFullSeriesPack`, `_isSingleRelease`, `_matchEpisodeNumber`, `_parseRSS`, `_populateMagnetLinks`, `_resolveBgmTitles`, `_resolveMagnetFromDetailPage`, `_resolveMagnetFromTorrent`, `_sanitizeTitle`, `_searchByQuery`, `_searchByTitles`, `_stripCDATA`, `_toAnimeTorrent`, `_zeropad`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: results (100 results)
  - `GET https://mikanani.kas.pub//RSS/Search?searchstr=One%20Piece` → 200
  - `GET https://mikanani.kas.pub/Download/20260928/5a46994e26102dd7d1c48ef8c14e4282df61f2e6.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260928/5f647b282e8f644ca72ba425179a64e40eae8d02.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260921/ad9c4f4a9de877fdd3829ee213c096f5f5c09022.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260928/098f9c89da8a2a65f11d98988369fc0909985c7a.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260928/eb7d7d0cfdc65f4d8dfcb1723f640cac05d060e5.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260921/b64be807cb795c65c59d2e792bd44c1e54e2262c.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260914/8328ddcd0d4164f2b8b245c931a222cbbe41640a.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260914/7d483064da661432651ad93b040ac19696f8d649.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260921/a37356391096b7a35c77747d0e54541586c5bf96.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260921/dda8fa79d106fc6a0d634416a658b2e82f8bc8cb.torrent` → 200
  - `GET https://mikanani.kas.pub/Download/20260914/6f886c4ae19fb67a1ced68b28f9208fd5bceaf03.torrent` → 200
