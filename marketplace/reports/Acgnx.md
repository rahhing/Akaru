# Acgnx (`Acgnx`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `a2682aadd568006a325d56a2197ba2112e889cd3b062b15f2e3ba4e90cc3a467` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `Error`, `Math`, `RegExp`, `console`, `encodeURIComponent`, `fetch`, `isNaN`, `parseFloat`
- Host API paths: none
- Provider methods: `fetchAndParseRss`, `getHashFromMagnet`, `getLatest`, `getSettings`, `getTagContent`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseSizeToBytes`, `parseTorrentsFromXml`, `search`, `smartSearch`
- Placeholders: none
- Domains: `share.acgnx.se`

## Runtime verification

- Methods at runtime: `fetchAndParseRss`, `getHashFromMagnet`, `getLatest`, `getSettings`, `getTagContent`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `parseSizeToBytes`, `parseTorrentsFromXml`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: results (50 results)
  - `GET https://share.acgnx.se/rss.xml?keyword=One%20Piece` → 200
