# CornHub (18+) (`cornhub`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `0ebcbac0bfe94454580106c032e7a5913f090ad9431cb4c79e26989b1ed2cd95` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `Number`, `Set`, `String`, `encodeURIComponent`, `fetch`, `isNaN`, `parseInt`
- Host API paths: none
- Provider methods: `_baseUrl`, `_decode`, `_dedupeVideos`, `_extractFlashvars`, `_extractScriptJsonLd`, `_extractVideoSources`, `_fetchText`, `_flattenJsonLd`, `_getPornhubId`, `_jsonLdToVideo`, `_match`, `_normalizeTitle`, `_normalizeUrl`, `_parseJsonLdList`, `_parseJsonLdVideo`, `_parseSearchPage`, `_sanitizeQuery`, `_stripTags`, `_trimSlash`, `_watchUrl`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.pornhub.com`

## Runtime verification

- Methods at runtime: `_baseUrl`, `_decode`, `_dedupeVideos`, `_extractFlashvars`, `_extractScriptJsonLd`, `_extractVideoSources`, `_fetchText`, `_flattenJsonLd`, `_getPornhubId`, `_jsonLdToVideo`, `_match`, `_normalizeTitle`, `_normalizeUrl`, `_parseJsonLdList`, `_parseJsonLdVideo`, `_parseSearchPage`, `_sanitizeQuery`, `_stripTags`, `_trimSlash`, `_watchUrl`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (43 results)
  - `GET https://www.pornhub.com/video/search?search=One%20Piece&page=1` → 200
  - `GET https://www.pornhub.com/video/search?search=One%20Piece` → 200
  - `GET https://www.pornhub.com/video/search?search=One%20Piece&page=1` → 200
  - `GET https://www.pornhub.com/video/search?search=One%20Piece` → 200
