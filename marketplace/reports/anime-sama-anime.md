# Anime-Sama (`anime-sama-anime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `ead143b84ff5ff0b3e85319150038b03aa0ef3d2253b30caa2c2dfe4e487e17c` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Array`, `Boolean`, `Date`, `JSON`, `LoadDoc`, `Map`, `Math`, `Number`, `Object`, `Promise`, `Set`, `String`, `URLSearchParams`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`, `fetchPage`, `findEpisodeServer`, `findEpisodes`, `findSeasons`, `getServers`, `getSettings`, `loadLang`, `resolveLink`, `search`
- Placeholders: none
- Domains: `anime-sama.to`

## Runtime verification

- Methods at runtime: `cacheLang`, `cachePage`, `fetchPage`, `findEpisodeServer`, `findEpisodes`, `findSeasons`, `getServers`, `getSettings`, `loadLang`, `resolveLink`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (27 results)
  - `POST https://anime-sama.to/template-php/defaut/fetch.php` → 200
  - `GET https://anime-sama.to/catalogue/one-piece/` → 200
