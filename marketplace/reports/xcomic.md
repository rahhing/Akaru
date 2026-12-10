# xComic (`xcomic`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `77693db8106cbfb9f0f26b9c06e23ee4aa01543a34eaab8ee3b7837bf0330176` |

## Findings

None.

## Static analysis

- Host globals: `Boolean`, `Error`, `Math`, `Number`, `Set`, `URL`, `URLSearchParams`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `absoluteURL`, `chapterSortValue`, `constructor`, `decodeHtml`, `extractChapterNumber`, `findChapterPages`, `findChapters`, `getSettings`, `isChapterImage`, `languageFromFlag`, `parseSourceChapters`, `parseSources`, `request`, `search`, `stripTags`
- Placeholders: none
- Domains: `xcomic.me`

## Runtime verification

- Methods at runtime: `absoluteURL`, `chapterSortValue`, `decodeHtml`, `extractChapterNumber`, `findChapterPages`, `findChapters`, `getSettings`, `isChapterImage`, `languageFromFlag`, `parseSourceChapters`, `parseSources`, `request`, `search`, `stripTags`
- getSettings: valid
- Live `search("One Piece")`: results (48 results)
  - `GET https://xcomic.me/search?word=One+Piece&sortby=score&page=1` → 200
