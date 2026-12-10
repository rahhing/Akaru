# SeaDex (`seadex`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.4 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `463b84f1b98818ac7725edaaa6d00393793a6f8b5292695fdd6d4bbb64c20f1b` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$habari`, `Error`, `LoadDoc`, `Promise`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: `$habari.parse`
- Provider methods: `fetchRecords`, `fetchTorrents`, `findTorrents`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getTorrentSize`, `getUri`, `search`, `smartSearch`, `toAnimeTorrent`
- Placeholders: none
- Domains: `releases.moe`

## Runtime verification

- Methods at runtime: `fetchRecords`, `fetchTorrents`, `findTorrents`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `getTorrentSize`, `getUri`, `search`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (12 results)
  - `GET https://releases.moe/api/collections/entries/records?page=1&perPage=1&filter=alID%3D%2221%22&skipTotal=1&expand=trs` → 200
  - `GET https://nyaa.si/view/1928342` → 429
  - `GET https://nyaa.si/view/1701433` → 429
  - `GET https://nyaa.si/view/2121888` → 200
  - `GET https://nyaa.si/view/2130619` → 429
  - `GET https://nyaa.si/view/1777226` → 429
  - `GET https://nyaa.si/view/1471979` → 429
  - `GET https://nyaa.si/view/2079536` → 429
  - `GET https://nyaa.si/view/2074321` → 200
  - `GET https://nyaa.si/view/2084955` → 200
  - `GET https://nyaa.si/view/2070708` → 200
  - `GET https://nyaa.si/view/2069777` → 200
