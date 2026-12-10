# MangaFire (`dipland-mangafire`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.1.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `2a04aa0851d8d4eb9121ba9bc1dab012cdf5ab85f1d6ef752ae5d81edd12ab2a` |

## Findings

None.

## Static analysis

- Host globals: `Buffer`, `URL`, `Uint8Array`, `fetch`
- Host API paths: `Buffer.from`
- Provider methods: `atob`, `base64UrlEncode`, `encryptStage`, `fetchChaptersForLanguage`, `findChapterPages`, `findChapters`, `generate`, `getSettings`, `normalizeLanguageCode`, `search`, `sign`, `textEncode`
- Placeholders: none
- Domains: `mangafire.to`

## Runtime verification

- Methods at runtime: `atob`, `base64UrlEncode`, `encryptStage`, `fetchChaptersForLanguage`, `findChapterPages`, `findChapters`, `generate`, `getSettings`, `normalizeLanguageCode`, `search`, `sign`, `textEncode`
- getSettings: valid
- Live `search("One Piece")`: results (30 results)
  - `GET https://mangafire.to/api/titles?content_rating%5B%5D=safe&content_rating%5B%5D=suggestive&keyword=One+Piece&limit=30&order%5Brelevance%5D=desc&page=1&vrf=8sK3xtqdFZdOu6WNqS1bZ0shnUDqyRXMnh4NlZ7aYCPUhmAbm1C1qPzeL_OIIf0obIggCZIHJHIF_VdagQOsZhrpZQ2iXzntHY8Cg7W5eka0UiGldpxaASaCTd07GYK-lYHkc6Z4OtJ90wsGVySTUskt9w` → 200
