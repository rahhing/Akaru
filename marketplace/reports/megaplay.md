# Megaplay (`megaplay`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5ed155ed04a73ac802e5c4d5b2df04a656aa0e701a0becc457c6b0363e1fba31` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Number`, `String`, `URL`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `anilistRequest`, `constructor`, `extractFileId`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `parseMediaId`, `request`, `search`
- Placeholders: none
- Domains: `anilist.co`, `enc-dec.app`, `graphql.anilist.co`, `megaplay.buzz`

## Runtime verification

- Methods at runtime: `anilistRequest`, `extractFileId`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `parseMediaId`, `request`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (25 results)
  - `POST https://graphql.anilist.co` → 200
