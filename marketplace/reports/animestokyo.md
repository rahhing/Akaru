# Animes Tokyo (`animestokyo`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as http-error: POST https://animes.tokyo/wp-json/kiranime/v1/anime/advancedsearch?_locale=user&page=1 answered 522 |
| Payload SHA-256 | `681d7242b589a434c0af4c7117b06e24476f13ec674a2f89ceb58757177cb5b9` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `LoadDoc`, `Math`, `Number`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `decodeBase64`, `extractBlogger`, `extractEmbedUrl`, `extractUniversal`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `itagQuality`, `normalizeUrl`, `search`
- Placeholders: none
- Domains: `animes.tokyo`, `www.blogger.com`

## Runtime verification

- Methods at runtime: `decodeBase64`, `extractBlogger`, `extractEmbedUrl`, `extractUniversal`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `itagQuality`, `normalizeUrl`, `search`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; POST https://animes.tokyo/wp-json/kiranime/v1/anime/advancedsearch?_locale=user&page=1 answered 522)
  - `POST https://animes.tokyo/wp-json/kiranime/v1/anime/advancedsearch?_locale=user&page=1` → 522
