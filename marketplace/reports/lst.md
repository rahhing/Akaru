# LST (`lst`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: the extension needs user configuration before it can search |
| Payload SHA-256 | `0b87220ee29d2383c9d025adb463eee232975280e6c344d6abd7b62104a74c99` |

## Findings

None.

## Static analysis

- Host globals: `Boolean`, `Date`, `Error`, `Object`, `String`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `encodeQuery`, `fetchTorrents`, `formatSize`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `infoHashFromMagnet`, `isBatch`, `parseReleaseGroup`, `parseResolution`, `search`, `smartSearch`, `toAnimeTorrent`
- Placeholders: `anime_category_ids`, `api_token`, `base_url`
- Domains: `lst.gg`

## Runtime verification

- Methods at runtime: `encodeQuery`, `fetchTorrents`, `formatSize`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `infoHashFromMagnet`, `isBatch`, `parseReleaseGroup`, `parseResolution`, `search`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
