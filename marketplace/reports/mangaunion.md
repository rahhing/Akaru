# MangaUnion (`mangaunion`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d066db0a190d17938db781473a9ef462ef0e2f41e18c1ceadc1738010b8bee4a` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Buffer`, `CryptoJS`, `Error`, `Math`, `Number`, `Promise`, `Set`, `String`, `Uint32Array`, `Uint8Array`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `Buffer.from`, `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.stringify`
- Provider methods: `chacha20`, `chapterNumber`, `decodeBase64`, `encodeBase64`, `findChapterPages`, `findChapters`, `getSettings`, `imageType`, `imageUrl`, `mangaSlug`, `request`, `search`
- Placeholders: none
- Domains: `api.mangaunion.com`, `mangaunion.com`

## Runtime verification

- Methods at runtime: `chacha20`, `chapterNumber`, `decodeBase64`, `encodeBase64`, `findChapterPages`, `findChapters`, `getSettings`, `imageType`, `imageUrl`, `mangaSlug`, `request`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (25 results)
  - `GET https://api.mangaunion.com/api/v1/manga?q=One%20Piece&limit=25&page=1` → 200
