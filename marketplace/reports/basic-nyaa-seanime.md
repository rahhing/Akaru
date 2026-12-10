# Basic Nyaa (`basic-nyaa-seanime`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `280b437f722f773b380b07453327aea11444f02c0cbc9b99bf33791ecfb703c0` |

## Findings

- Provider lacks getLatest; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Date`, `Error`, `Math`, `RegExp`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `fetchTorrents`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseXML`, `search`, `smartSearch`, `toAnimeTorrent`
- Placeholders: none
- Domains: `nyaa.si`

## Runtime verification

- Methods at runtime: `fetchTorrents`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseXML`, `search`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (75 results)
  - `GET https://nyaa.si/?page=rss&q=+One%20Piece&c=0_0` → 200
