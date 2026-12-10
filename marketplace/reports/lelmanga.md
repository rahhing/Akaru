# LelManga (`lelmanga`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `820508642ffae5afdfef4087ff2c6162d9eb9e78ec2345cf887cf8179e12e7e4` |

## Findings

None.

## Static analysis

- Host globals: `Set`, `URL`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.lelmanga.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (2 results)
  - `GET https://www.lelmanga.com/?s=One%20Piece` → 200
