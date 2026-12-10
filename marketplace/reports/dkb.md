# DKB (`dkb`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5300a7afc45169548f7a5c10859d9dc1eebadb7ee9463a6e8941231c3d5a2e4b` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `Error`, `JSON`, `Math`, `Object`, `Promise`, `String`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- Placeholders: none
- Domains: `api.ani.zip`, `dkb.lowpolyfire.com`, `nyaa.si`

## Runtime verification

- Methods at runtime: `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://dkb.lowpolyfire.com/index/releases?query=One%20Piece` → 200
