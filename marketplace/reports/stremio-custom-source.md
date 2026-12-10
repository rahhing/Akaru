# Stremio Catalog (`stremio-custom-source`)

| | |
|---|---|
| Kind | custom-source |
| Language | javascript |
| Version | 0.10.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d5c62a2b6d42435ef4ddbf6407e772fb0c2fb4805820bb75c0440cb9519a485f` |

## Findings

- no top-level `class Provider` found statically

## Static analysis

- Host globals: `$store`, `Array`, `CryptoJS`, `Error`, `FormData`, `JSON`, `Math`, `Number`, `Object`, `Promise`, `Set`, `String`, `console`, `encodeURIComponent`, `fetch`, `globalThis`, `isNaN`, `parseFloat`, `parseInt`
- Host API paths: `$store.get`, `$store.getOrSet`, `$store.set`, `CryptoJS.enc`, `CryptoJS.enc.Base64`, `CryptoJS.enc.Base64.stringify`, `CryptoJS.enc.Utf8`, `CryptoJS.enc.Utf8.parse`
- Provider methods: none
- Placeholders: `catalogId`, `catalogType`, `manifestUrl`
- Domains: none

## Runtime verification

- Methods at runtime: `buildEpisode`, `buildEpisodeMappings`, `buildMappings`, `buildMovieEpisode`, `classifyVideos`, `fetchMeta`, `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getLookup`, `getManga`, `getMangaDetails`, `getManifest`, `getSettings`, `getStremio`, `hashStremioKey`, `listAnime`, `listManga`, `metaToAnimeMetadata`, `metaToBaseAnime`, `parseImdbRating`, `parseYear`, `resolveLookup`, `storeLookupEntry`, `stremioIdToLocalId`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
