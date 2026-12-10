# ACG.RIP (`acg-rip-provider`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `6b4bd41c16ec2b0c20794aa04cb6fd9e693de7248becb09c7ad195d193d94e81` |

## Findings

- Provider lacks getTorrentInfoHash; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `$torrentUtils`, `Date`, `Error`, `LoadDoc`, `Math`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: `$torrentUtils.getMagnetLinkFromTorrentData`
- Provider methods: `getLatest`, `getSettings`, `getTorrentMagnetLink`, `parseDate`, `parseResolution`, `parseResults`, `parseSize`, `search`, `smartSearch`
- Placeholders: none
- Domains: `acg.rip`

## Runtime verification

- Methods at runtime: `getLatest`, `getSettings`, `getTorrentMagnetLink`, `parseDate`, `parseResolution`, `parseResults`, `parseSize`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: results (30 results)
  - `GET https://acg.rip/?term=One%20Piece` → 200
