# SubsPlease (`SubsPlease-Provider`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `7c0e1249b8e1bed1e598ea1c375a034f845e7bae8b6bf84c7cf63d46621ee38b` |

## Findings

- Provider lacks getTorrentInfoHash; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Date`, `Error`, `String`, `encodeURIComponent`, `fetch`, `isNaN`, `parseInt`
- Host API paths: none
- Provider methods: `apiReleaseToAnimeTorrents`, `fetchAndParseSearchResults`, `getHashFromMagnet`, `getLatest`, `getSettings`, `getSizeFromMagnet`, `getTorrentMagnetLink`, `search`, `smartSearch`
- Placeholders: none
- Domains: `subsplease.org`

## Runtime verification

- Methods at runtime: `apiReleaseToAnimeTorrents`, `fetchAndParseSearchResults`, `getHashFromMagnet`, `getLatest`, `getSettings`, `getSizeFromMagnet`, `getTorrentMagnetLink`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: results (90 results)
  - `GET https://subsplease.org/api/?f=search&tz=UTC&s=One%20Piece` → 200
