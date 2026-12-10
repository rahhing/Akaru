# MangaDex (`mangadex`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `79cb13582bb13e5de0e3c4f1da5062638fc7cbce98e97f3cb38fba27710fb4c1` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Error`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getContentRatingParams`, `getLanguageParams`, `getSettings`, `normalizeLanguageCode`, `search`
- Placeholders: none
- Domains: `api.mangadex.org`, `mangadex.org`, `uploads.mangadex.org`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getContentRatingParams`, `getLanguageParams`, `getSettings`, `normalizeLanguageCode`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (25 results)
  - `GET https://api.mangadex.org/manga?title=One%20Piece&limit=25&offset=0&order[relevance]=desc&contentRating[]=safe&contentRating[]=suggestive&contentRating[]=erotica&contentRating[]=pornographic&includes[]=cover_art` → 200
