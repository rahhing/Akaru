# Simkl (`simkl`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.1.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d00ff99e4707240f33437426e33541569e8d533d0988135c5e796607e90583e4` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `Date`, `Error`, `Math`, `Number`, `Object`, `Promise`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `_parseDate`, `_toStatus`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: `api-key`
- Domains: `api.simkl.com`, `simkl.com`, `simkl.in`

## Runtime verification

- Methods at runtime: `_parseDate`, `_toStatus`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
