# ThePiratebay (`thepiratebay`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `8919651cebea8e15bcb3a6ee819a22752bbe3b09d0028e90e5f029c1f2bff334` |

## Findings

- Provider lacks smartSearch; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Date`, `Number`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `buildMagnet`, `extractResolution`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`
- Placeholders: none
- Domains: `apibay.org`

## Runtime verification

- Methods at runtime: `buildMagnet`, `extractResolution`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (100 results)
  - `GET https://apibay.org/q.php?q=One%20Piece` → 200
