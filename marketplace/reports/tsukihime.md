# Tsukihime (`tsukihime`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 0.1.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bd674a14dccee1d00c8c9f4e3a431eecc9c29ca0e8d7746fe2641d754593b04e` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Date`, `Error`, `Math`, `Number`, `Object`, `Promise`, `String`, `console`, `encodeURIComponent`, `fetch`, `isFinite`, `isNaN`, `parseInt`
- Host API paths: none
- Provider methods: `addTrackers`, `apiBase`, `applySmartFilters`, `enrich`, `fetchAnimeTorrents`, `fetchDetail`, `fetchList`, `fetchPage`, `fetchSearch`, `fetchSeeders`, `finalize`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `includeAdult`, `maxResults`, `resolveInternalId`, `search`, `searchDepth`, `smartSearch`, `toAnimeTorrent`
- Placeholders: none
- Domains: `api.tsukihime.org`, `nekobt.to`, `nyaa.si`, `sukebei.nyaa.si`, `tsukihime.org`

## Runtime verification

- Methods at runtime: `addTrackers`, `apiBase`, `applySmartFilters`, `enrich`, `fetchAnimeTorrents`, `fetchDetail`, `fetchList`, `fetchPage`, `fetchSearch`, `fetchSeeders`, `finalize`, `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `includeAdult`, `maxResults`, `resolveInternalId`, `search`, `searchDepth`, `smartSearch`, `toAnimeTorrent`
- getSettings: valid
- Live `search("One Piece")`: results (50 results)
  - `GET https://api.tsukihime.org/v1/search/torrents?q=One%20Piece&limit=100&offset=0` → 200
