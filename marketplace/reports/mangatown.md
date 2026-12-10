# MangaTown (`mangatown`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `4dfa71d2331ff7ad74e67699322eb08340801f618ed0fcd55275c04f787d89cf` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `Map`, `Number`, `RegExp`, `Set`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `absoluteURL`, `chapterNumber`, `constructor`, `decodeHTML`, `fetchHTML`, `findAnchorWithClass`, `findChapterPages`, `findChapters`, `getAttribute`, `getSettings`, `mangaSlug`, `readerImageURL`, `readerPageTargets`, `search`, `stripTags`
- Placeholders: none
- Domains: `www.mangatown.com`

## Runtime verification

- Methods at runtime: `absoluteURL`, `chapterNumber`, `decodeHTML`, `fetchHTML`, `findAnchorWithClass`, `findChapterPages`, `findChapters`, `getAttribute`, `getSettings`, `mangaSlug`, `readerImageURL`, `readerPageTargets`, `search`, `stripTags`
- getSettings: valid
- Live `search("One Piece")`: results (17 results)
  - `GET https://www.mangatown.com/search?name=One%20Piece` → 200
