# AniBT (`anibt`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | javascript |
| Version | 1.1.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `a5432b71a1914be14dbf511da42325cc39b0ba02fa2129b6157e8cf280ad808a` |

## Findings

None.

## Static analysis

- Host globals: `$habari`, `Array`, `Boolean`, `Date`, `Math`, `Promise`, `String`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseInt`
- Host API paths: `$habari.parse`
- Provider methods: `_buildQueries`, `_fetchReleases`, `_matchesEpisode`, `_rawContainsEpisode`, `_resolveBgmIds`, `_searchBgmIds`, `_selectBestBgmId`, `_toAnimeTorrent`, `constructor`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- Placeholders: none
- Domains: `anibt.net`

## Runtime verification

- Methods at runtime: `_buildQueries`, `_fetchReleases`, `_matchesEpisode`, `_rawContainsEpisode`, `_resolveBgmIds`, `_searchBgmIds`, `_selectBestBgmId`, `_toAnimeTorrent`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: results (17 results)
  - `GET https://anibt.net/api/bgm/search?q=One%20Piece&limit=5` → 200
  - `GET https://anibt.net/api/anime/groups?bgmId=975` → 200
  - `GET https://anibt.net/api/anime/groups?bgmId=258349` → 200
  - `GET https://anibt.net/api/anime/groups?bgmId=1995` → 200
  - `GET https://anibt.net/api/anime/groups?bgmId=1904` → 200
  - `GET https://anibt.net/api/anime/groups?bgmId=183591` → 200
