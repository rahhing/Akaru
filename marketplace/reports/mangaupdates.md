# MangaUpdates (`mangaupdates`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `31262fa49d379e2494d68fd9312463bf1221bea5daf5dce9582cd505565b4dc0` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `Math`, `Number`, `Promise`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: none
- Domains: `api.mangaupdates.com`, `www.mangaupdates.com`

## Runtime verification

- Methods at runtime: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
