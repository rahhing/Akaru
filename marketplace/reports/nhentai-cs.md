# nhentai (`nhentai-cs`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `a1a038dce0f2fccff6edd65685b1991544694cc0dcb57b0c42d62efa440dbb8c` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Boolean`, `Error`, `Math`, `Object`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `$store.getOrSet`, `$store.set`
- Provider methods: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getHeaders`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- Placeholders: `-tags`, `api-key`, `language`, `sort`, `tags`
- Domains: `nhentai.net`, `t.nhentai.net`

## Runtime verification

- Methods at runtime: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getHeaders`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
