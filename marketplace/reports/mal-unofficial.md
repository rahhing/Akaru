# MyAnimeList (`mal-unofficial`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check was not run |
| Payload SHA-256 | `78ecb38079a070f179bdac3f399f71d29742ed8d1901d4be716ca7ddd54f3467` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `Error`, `Math`, `String`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`, `mapFormat`, `mapSeason`, `mapStatus`, `parseDate`
- Placeholders: none
- Domains: `api.jikan.moe`

## Runtime verification

- Methods at runtime: `getAnime`, `getAnimeDetails`, `getAnimeMetadata`, `getAnimeWithRelations`, `getManga`, `getMangaDetails`, `getSettings`, `listAnime`, `listManga`, `mapFormat`, `mapSeason`, `mapStatus`, `parseDate`
- getSettings: valid
