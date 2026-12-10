# WebToons (`webtoons`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `e69a7dafd07a28bec8d586edc6f9400a9216582d5ed7caaacfdf10f4d0f3ff01` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Date`, `Error`, `Math`, `Number`, `RegExp`, `String`, `console`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_baseUrl`, `_cleanText`, `_decode`, `_dedupeSeries`, `_escapeRegExp`, `_fetchText`, `_firstMatch`, `_genres`, `_getMangaCache`, `_getPopularWebtoons`, `_getSeriesFromInput`, `_getTitleNo`, `_guessAuthorFromText`, `_hydrateSeriesLinks`, `_lang`, `_makeFallbackManga`, `_meta`, `_mobileSearchUrl`, `_mobileUrl`, `_normalizeUrl`, `_parseChapterCountFromText`, `_parseChapters`, `_parseSeriesLinks`, `_parseSeriesPage`, `_searchUrl`, `_searchWebtoons`, `_seriesToStoredManga`, `_setMangaCache`, `_statusFromHtml`, `_stripBrand`, `_trimSlash`, `_truncate`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: none
- Domains: `m.webtoons.com`, `www.webtoons.com`

## Runtime verification

- Methods at runtime: `_baseUrl`, `_cleanText`, `_decode`, `_dedupeSeries`, `_escapeRegExp`, `_fetchText`, `_firstMatch`, `_genres`, `_getMangaCache`, `_getPopularWebtoons`, `_getSeriesFromInput`, `_getTitleNo`, `_guessAuthorFromText`, `_hydrateSeriesLinks`, `_lang`, `_makeFallbackManga`, `_meta`, `_mobileSearchUrl`, `_mobileUrl`, `_normalizeUrl`, `_parseChapterCountFromText`, `_parseChapters`, `_parseSeriesLinks`, `_parseSeriesPage`, `_searchUrl`, `_searchWebtoons`, `_seriesToStoredManga`, `_setMangaCache`, `_statusFromHtml`, `_stripBrand`, `_trimSlash`, `_truncate`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
