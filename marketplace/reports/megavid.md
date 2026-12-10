# Megavid (`megavid`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `daceb1ac4aa84082585782bf2c7a9b8c916632067a09fcf8e2d3c5755328d31d` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Number`, `String`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `anilistRequest`, `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `request`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `megavid.buzz`

## Runtime verification

- Methods at runtime: `anilistRequest`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `request`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (25 results)
  - `POST https://graphql.anilist.co` → 200
