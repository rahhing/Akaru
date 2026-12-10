# DarkMahou (`darkmahou-provider`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.11 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as unreachable: request to https://darkmahou.io/?s=One%20Piece failed: error sending request for url (https://darkmahou.io/?s=One%20Piece): client error (Connect): tls handshake eof |
| Payload SHA-256 | `743d8fe7f5f3eb834922ead329fb3c3326862dea1a4f4f6c632ab98575de8a9b` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Date`, `Error`, `JSON`, `LoadDoc`, `Map`, `Math`, `Object`, `Promise`, `RegExp`, `Set`, `String`, `URL`, `URLSearchParams`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`, `setTimeout`, `undefined`
- Host API paths: none
- Provider methods: `applyFilters`, `fetchTorrents`, `getLatest`, `getName`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `isSora`, `makeTorrentObj`, `parseHTML`, `parseRegex`, `parseStructured`, `search`, `smartSearch`, `tryBypass`
- Placeholders: none
- Domains: `darkmahou.io`, `otakufilmes.org`

## Runtime verification

- Methods at runtime: `applyFilters`, `fetchTorrents`, `getLatest`, `getName`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `isSora`, `makeTorrentObj`, `parseHTML`, `parseRegex`, `parseStructured`, `search`, `smartSearch`, `tryBypass`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://darkmahou.io/?s=One%20Piece failed: error sending request for url (https://darkmahou.io/?s=One%20Piece): client error (Connect): tls handshake eof)
  - `GET https://darkmahou.io/?s=One%20Piece` → failed: request to https://darkmahou.io/?s=One%20Piece failed: error sending request for url (https://darkmahou.io/?s=One%20Piece): client error (Connect): tls handshake eof
