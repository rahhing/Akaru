# AnimoTVSlash (`animotvslash`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `84749b298b6ca7aca8e4ed24885e43ada150e80e544732a5726afd13d4da9e8a` |

## Findings

None.

## Static analysis

- Host globals: `Boolean`, `Error`, `Number`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animotvslash.org`, `animotvslash.ru`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (48 results)
  - `GET https://animotvslash.org/?s=One%20Piece` → 200
