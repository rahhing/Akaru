# TorrentClaw (anime) (`torrentclaw`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.5 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `36c8d0a5edbeb857924e8cec76ad37179241a16642cb2948d56ac09c76ceecbc` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `fetchTorrents`, `formatQuality`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`, `toAnimeTorrent`
- Placeholders: `apiKey`, `audioLang`, `subsLang`, `verifiedOnly`
- Domains: `torrentclaw.com`

## Runtime verification

- Methods at runtime: `fetchTorrents`, `formatQuality`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (49 results)
  - `GET https://torrentclaw.com/api/v1/search?q=One%20Piece&limit=50&type=show&genre=Animation` → 200
