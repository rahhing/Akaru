# TVMaze (`tvmaze-cs`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `bed482379e0ab6efc66246a39c27359a83744043f9e30093b221ac449de6615e` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Boolean`, `Error`, `Number`, `Object`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: `$store.get`, `$store.getOrSet`, `$store.set`
- Provider methods: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getHeaders`, `getManga`, `getMangaDetails`, `getMediaStatus`, `getSettings`, `listAnime`, `listManga`
- Placeholders: none
- Domains: `api.tvmaze.com`, `s4.anilist.co`

## Runtime verification

- Methods at runtime: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getHeaders`, `getManga`, `getMangaDetails`, `getMediaStatus`, `getSettings`, `listAnime`, `listManga`
- getSettings: valid
