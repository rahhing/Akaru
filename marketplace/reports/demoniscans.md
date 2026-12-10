# Demonic Scans (`demoniscans`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `15cc462939b495f44227cc8d4fe384e1642411955fa73cfa2571e07abfdccbdc` |

## Findings

None.

## Static analysis

- Host globals: `Set`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `fetchWithHeaders`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `demonicscans.org`

## Runtime verification

- Methods at runtime: `fetchWithHeaders`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (20 results)
  - `GET https://demonicscans.org/search.php?manga=One%20Piece` → 200
