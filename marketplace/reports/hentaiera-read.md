# HentaiEra (18+) (`hentaiera-read`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: GET https://hentaiera.com/search?q=One%20Piece answered 404 |
| Payload SHA-256 | `f6aa3c72aa9406412dc5bd2fb4e2f7d04d6b245f26bcd79de98ef019bfc84915` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Date`, `Error`, `LoadDoc`, `Math`, `Number`, `String`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `addSrcsetCandidates`, `applyImageTemplate`, `arrayContainsWord`, `cleanComparable`, `cleanSearchTitle`, `cleanText`, `constructor`, `decode`, `decodeEscapedUrl`, `expandMissingGalleryImages`, `extractUrlFromStyle`, `fetchText`, `findBestImageTemplate`, `findChapterPages`, `findChapters`, `firstMatch`, `galleryUrlLooksValid`, `getGalleryId`, `getGalleryLanguage`, `getGalleryTitle`, `getLatest`, `getProviderMap`, `getSettings`, `getSynonymsFromGallery`, `hasBlockedTags`, `imageNumber`, `isBlockedText`, `isCoverOrUiImage`, `isHentaieraImage`, `isThumbImage`, `looksLikeGalleryId`, `lookupStoredUrl`, `lookupTitleUrl`, `normalizeGalleryUrl`, `normalizeUrl`, `parseGalleryImages`, `parsePageCount`, `parseSearchResults`, `resolveToGalleryUrl`, `resultFromGalleryUrl`, `search`, `searchScore`, `setProviderMap`, `slugify`, `storeMapping`, `titleFromUrl`, `titleLooksLikeTagBlob`, `titleLooksRelevant`
- Placeholders: none
- Domains: `hentaiera.com`

## Runtime verification

- Methods at runtime: `addSrcsetCandidates`, `applyImageTemplate`, `arrayContainsWord`, `cleanComparable`, `cleanSearchTitle`, `cleanText`, `decode`, `decodeEscapedUrl`, `expandMissingGalleryImages`, `extractUrlFromStyle`, `fetchText`, `findBestImageTemplate`, `findChapterPages`, `findChapters`, `firstMatch`, `galleryUrlLooksValid`, `getGalleryId`, `getGalleryLanguage`, `getGalleryTitle`, `getLatest`, `getProviderMap`, `getSettings`, `getSynonymsFromGallery`, `hasBlockedTags`, `imageNumber`, `isBlockedText`, `isCoverOrUiImage`, `isHentaieraImage`, `isThumbImage`, `looksLikeGalleryId`, `lookupStoredUrl`, `lookupTitleUrl`, `normalizeGalleryUrl`, `normalizeUrl`, `parseGalleryImages`, `parsePageCount`, `parseSearchResults`, `resolveToGalleryUrl`, `resultFromGalleryUrl`, `search`, `searchScore`, `setProviderMap`, `slugify`, `storeMapping`, `titleFromUrl`, `titleLooksLikeTagBlob`, `titleLooksRelevant`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; GET https://hentaiera.com/search?q=One%20Piece answered 404)
  - `GET https://hentaiera.com/?s=One%20Piece` → 200
  - `GET https://hentaiera.com/gallery/1792647/` → 200
  - `GET https://hentaiera.com/gallery/1792646/` → 200
  - `GET https://hentaiera.com/gallery/1792645/` → 200
  - `GET https://hentaiera.com/gallery/1792644/` → 200
  - `GET https://hentaiera.com/gallery/1792643/` → 200
  - `GET https://hentaiera.com/gallery/1792642/` → 200
  - `GET https://hentaiera.com/gallery/1792641/` → 200
  - `GET https://hentaiera.com/gallery/1792640/` → 200
  - `GET https://hentaiera.com/gallery/1792639/` → 200
  - `GET https://hentaiera.com/gallery/1792638/` → 200
  - `GET https://hentaiera.com/gallery/1792637/` → 200
