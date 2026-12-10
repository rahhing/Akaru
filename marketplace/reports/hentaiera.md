# HentaiEra (18+) (`hentaiera`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check was not run |
| Payload SHA-256 | `5599f4924b890197d1a84aa24d73e6f5b1d77656a652b4d59be522b67071557a` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Date`, `Error`, `Math`, `Number`, `RegExp`, `String`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `arrayContainsWord`, `cleanComparable`, `cleanSearchTitle`, `cleanText`, `decode`, `escapeRegExp`, `fetchGallery`, `fetchText`, `firstMatch`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getGalleryId`, `getGalleryLanguage`, `getGalleryTitle`, `getLatestGalleries`, `getManga`, `getMangaDetails`, `getSettings`, `hasBlockedTags`, `hashString`, `isBlockedText`, `listAnime`, `listManga`, `mapFormat`, `mapStatus`, `meta`, `normalizeGalleryUrl`, `normalizeUrl`, `parseGalleryLinks`, `parsePageCount`, `parseSynonyms`, `parseTags`, `parseYear`, `searchGalleries`, `searchScore`, `slugify`, `titleFromUrl`
- Placeholders: none
- Domains: `hentaiera.com`

## Runtime verification

- Methods at runtime: `arrayContainsWord`, `cleanComparable`, `cleanSearchTitle`, `cleanText`, `decode`, `escapeRegExp`, `fetchGallery`, `fetchText`, `firstMatch`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getGalleryId`, `getGalleryLanguage`, `getGalleryTitle`, `getLatestGalleries`, `getManga`, `getMangaDetails`, `getSettings`, `hasBlockedTags`, `hashString`, `isBlockedText`, `listAnime`, `listManga`, `mapFormat`, `mapStatus`, `meta`, `normalizeGalleryUrl`, `normalizeUrl`, `parseGalleryLinks`, `parsePageCount`, `parseSynonyms`, `parseTags`, `parseYear`, `searchGalleries`, `searchScore`, `slugify`, `titleFromUrl`
- getSettings: valid
