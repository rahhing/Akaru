# WebToons (`webtoons-manhua`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `20e7035d246f9e9df60ed4c3cc59b51358b5e7d273433cb00a9dc546ff9aa61b` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `LoadDoc`, `Number`, `RegExp`, `String`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `cleanChapterTitle`, `cleanSearchTitle`, `cleanText`, `constructor`, `decode`, `dedupeChapters`, `escapeRegExp`, `fetchHTML`, `findChapterPages`, `findChapters`, `firstMatch`, `getEpisodeNo`, `getPopular`, `getSeriesTitle`, `getSettings`, `getTitleNo`, `hasPagination`, `isWebtoonPageImage`, `meta`, `normalizeUrl`, `parseChaptersFromHTML`, `parsePageImages`, `parseSearchResults`, `search`, `toListUrl`, `withPage`
- Placeholders: none
- Domains: `m.webtoons.com`, `www.webtoons.com`

## Runtime verification

- Methods at runtime: `cleanChapterTitle`, `cleanSearchTitle`, `cleanText`, `decode`, `dedupeChapters`, `escapeRegExp`, `fetchHTML`, `findChapterPages`, `findChapters`, `firstMatch`, `getEpisodeNo`, `getPopular`, `getSeriesTitle`, `getSettings`, `getTitleNo`, `hasPagination`, `isWebtoonPageImage`, `meta`, `normalizeUrl`, `parseChaptersFromHTML`, `parsePageImages`, `parseSearchResults`, `search`, `toListUrl`, `withPage`
- getSettings: valid
- Live `search("One Piece")`: results (15 results)
  - `GET https://www.webtoons.com/en/search?keyword=One%20Piece` → 200
