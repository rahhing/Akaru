# ManhuaPlus (`manhuaplus`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bb9863043bd610728da068ac7a0880d818ea49105a34ac0125584ea8009f6c0f` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `Number`, `RegExp`, `Set`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `absoluteURL`, `constructor`, `decodeHTML`, `fetchHTML`, `fetchJSON`, `findAnchorWithClass`, `findChapterPages`, `findChapters`, `getAttribute`, `getSettings`, `mangaPageURL`, `parseChapterNumber`, `search`, `stripTags`
- Placeholders: none
- Domains: `manhuaplus.top`

## Runtime verification

- Methods at runtime: `absoluteURL`, `decodeHTML`, `fetchHTML`, `fetchJSON`, `findAnchorWithClass`, `findChapterPages`, `findChapters`, `getAttribute`, `getSettings`, `mangaPageURL`, `parseChapterNumber`, `search`, `stripTags`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `GET https://manhuaplus.top/search?keyword=One+Piece` → 200
