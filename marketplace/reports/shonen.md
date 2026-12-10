# Shonen (`shonen`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `fbd36f1aab77006d10993ab379335d1ebd78521370cf5085d27bd1042f116284` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `Number`, `Set`, `String`, `URL`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `shonen.to`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (30 results)
  - `GET https://shonen.to/browse?q=One+Piece` → 200
