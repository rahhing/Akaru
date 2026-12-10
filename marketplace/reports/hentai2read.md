# Hentai2Read (18+) (`hentai2read`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `4ed80fc92b9b249fed50dbbf4fe73edf81c043b076d3bd3f3c7725a207bd8637` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `Error`, `JSON`, `LoadDoc`, `Math`, `Number`, `String`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `chapterNumberFromUrl`, `cleanChapterTitle`, `cleanComparable`, `cleanSearchTitle`, `cleanText`, `constructor`, `decode`, `dedupeChapters`, `extractYear`, `fetchText`, `findChapterPages`, `findChapters`, `firstMatch`, `getLatest`, `getSettings`, `isBlockedText`, `isChapterUrl`, `isMangaUrl`, `normalizeMangaUrl`, `normalizeUrl`, `parseChapterImages`, `parseChapters`, `parseSearchResults`, `resultFromMangaUrl`, `sameMangaBase`, `search`, `slugify`, `titleFromUrl`, `titleLooksRelevant`, `toTitle`
- Placeholders: none
- Domains: `hentai2read.com`, `hentaicdn.com`

## Runtime verification

- Methods at runtime: `chapterNumberFromUrl`, `cleanChapterTitle`, `cleanComparable`, `cleanSearchTitle`, `cleanText`, `decode`, `dedupeChapters`, `extractYear`, `fetchText`, `findChapterPages`, `findChapters`, `firstMatch`, `getLatest`, `getSettings`, `isBlockedText`, `isChapterUrl`, `isMangaUrl`, `normalizeMangaUrl`, `normalizeUrl`, `parseChapterImages`, `parseChapters`, `parseSearchResults`, `resultFromMangaUrl`, `sameMangaBase`, `search`, `slugify`, `titleFromUrl`, `titleLooksRelevant`, `toTitle`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://hentai2read.com/one_piece/` → 403, bot challenge
  - `GET https://hentai2read.com/hentai-search?search=One%20Piece` → 403, bot challenge
  - `GET https://hentai2read.com/hentai-search/?search=One%20Piece` → 403, bot challenge
  - `GET https://hentai2read.com/hentai-search?q=One%20Piece` → 403, bot challenge
  - `GET https://hentai2read.com/hentai-search/?q=One%20Piece` → 403, bot challenge
  - `GET https://hentai2read.com/search?query=One%20Piece` → 403, bot challenge
  - `GET https://hentai2read.com/search/?query=One%20Piece` → 403, bot challenge
  - `GET https://hentai2read.com/hentai-list/all/any/all/last-added` → 403, bot challenge
