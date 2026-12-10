# NihonKuni (`nihonkuni`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `cb805cf23816f9da26dfb69d2222357108307c1b3643c0726e01530e94e0106e` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Date`, `LoadDoc`, `Math`, `Number`, `Object`, `Set`, `arguments`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `chapterLinkBase`, `chapterListUrl`, `constructor`
- Placeholders: none
- Domains: `nihonkuni.com`

## Runtime verification

- Methods at runtime: `absolute`, `buildHeaders`, `chapterLinkBase`, `chapterListUrl`, `chapterNumber`, `coverUrl`, `fetchHtml`, `fetchPage`, `findChapterPages`, `findChapters`, `fragmentAnchors`, `getSettings`, `imgAttr`, `pageAnchors`, `parseAbsoluteDate`, `parseChapters`, `parsePages`, `parseRelativeDate`, `parseSearch`, `resolve`, `search`, `searchUrl`, `within`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://nihonkuni.com/manga-list.html?name=One%20Piece&page=1&author=&group=&m_status=&sort=views&genre=&ungenre=` → 200
