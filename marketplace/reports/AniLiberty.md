# AniLiberty (`AniLiberty`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `396d7f28016845ee0ff9677bbb5f61f2d434625c02340f7fbb5f9fbe8d784f54` |

## Findings

- Provider lacks getTorrentInfoHash; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Error`, `Math`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `bytesToHuman`, `extractEpisode`, `fetchTorrents`, `getLatest`, `getSettings`, `getTorrentMagnetLink`, `isBatch`, `isBest`, `search`, `smartSearch`, `toAnimeTorrent`
- Placeholders: none
- Domains: `aniliberty.top`

## Runtime verification

- Methods at runtime: `bytesToHuman`, `extractEpisode`, `fetchTorrents`, `getLatest`, `getSettings`, `getTorrentMagnetLink`, `isBatch`, `isBest`, `search`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (17 results)
  - `GET https://aniliberty.top/api/v1/app/search/releases?query=One%20Piece&include=id,name` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/10290?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/10291?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/10427?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/1210?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/8335?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/8350?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/8370?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/8763?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/9048?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/10083?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
  - `GET https://aniliberty.top/api/v1/anime/torrents/release/10372?include=id,hash,size,label,magnet,seeders,leechers,completed_times,created_at,description,is_hardsub,quality,codec,type` → 200
