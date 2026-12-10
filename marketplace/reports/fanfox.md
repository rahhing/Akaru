# FanFox (`fanfox`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `00a0f1a41debbf91beacc9f6714129ab042eef666b3a1c60aa3b5002ad991af2` |

## Findings

None.

## Static analysis

- Host globals: `LoadDoc`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `normalizeUrl`, `search`
- Placeholders: none
- Domains: `m.fanfox.net`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `normalizeUrl`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (10 results)
  - `GET https://m.fanfox.net/search?k=One%20Piece` → 200
