# Tokyo Toshokan (`Tokyo-Toshokan-Provider`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: Error: Failed to fetch search results from Tokyo Toshokan, status: 403 |
| Payload SHA-256 | `2fe753ac1429c33bfb8326936a2de568956f0be82b9df4388a2ec295bd7bc293` |

## Findings

- Provider lacks getTorrentInfoHash; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Date`, `Error`, `LoadDoc`, `Math`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `formatName`, `getLatest`, `getSettings`, `getTorrentMagnetLink`, `parseDate`, `parseEpisodeNumber`, `parseIsBatch`, `parseResolution`, `parseResults`, `parseSize`, `parseStats`, `search`, `smartSearch`
- Placeholders: none
- Domains: `www.tokyotosho.info`

## Runtime verification

- Methods at runtime: `formatName`, `getLatest`, `getSettings`, `getTorrentMagnetLink`, `parseDate`, `parseEpisodeNumber`, `parseIsBatch`, `parseResolution`, `parseResults`, `parseSize`, `parseStats`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; Error: Failed to fetch search results from Tokyo Toshokan, status: 403)
  - `GET https://www.tokyotosho.info/search.php?terms=One%20Piece&cat=1` → 403, bot challenge
