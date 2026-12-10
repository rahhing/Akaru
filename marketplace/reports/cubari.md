# Cubari (`cubari`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5eb18b9b477720aa4ebe6e8898a631b14be7ff126a78690afdb2061d7411a97f` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Object`, `URL`, `btoa`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `extractSourceAndSlug`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: `remoteStorageUrl`, `rsHref`, `rsToken`
- Domains: `cubari.moe`, `gist.githubusercontent.com`, `raw.githubusercontent.com`

## Runtime verification

- Methods at runtime: `extractSourceAndSlug`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
