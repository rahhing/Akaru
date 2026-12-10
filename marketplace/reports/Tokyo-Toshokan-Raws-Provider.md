# Tokyo Toshokan (Raws) (`Tokyo-Toshokan-Raws-Provider`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: Error: Failed to fetch search results from Tokyo Toshokan, status: 403 |
| Payload SHA-256 | `ca18e5b2a7e93aefc6d13f2249e2e8e7a4f4975f5f4ec4d4a01ad3938cb020d2` |

## Findings

- Provider lacks getTorrentInfoHash; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Date`, `Error`, `LoadDoc`, `Math`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `getLatest`, `getSettings`, `getTorrentMagnetLink`, `parseDate`, `parseResolution`, `parseResults`, `parseSize`, `parseStats`, `search`, `smartSearch`
- Placeholders: none
- Domains: `www.tokyotosho.info`

## Runtime verification

- Methods at runtime: `getLatest`, `getSettings`, `getTorrentMagnetLink`, `parseDate`, `parseResolution`, `parseResults`, `parseSize`, `parseStats`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; Error: Failed to fetch search results from Tokyo Toshokan, status: 403)
  - `GET https://www.tokyotosho.info/search.php?terms=One%20Piece&type=7` → 403, bot challenge
