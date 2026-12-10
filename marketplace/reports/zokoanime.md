# ZokoAnime (`zokoanime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `093fff976a56c32fed669b84834be847754748c53299f8c49979248dfaac75ce` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Number`, `Object`, `String`, `console`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `anilistRequest`, `constructor`, `decodeBase64`, `decodeUtf8`, `deobfuscate`, `extractPayload`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `request`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `zokoanime.video`

## Runtime verification

- Methods at runtime: `anilistRequest`, `decodeBase64`, `decodeUtf8`, `deobfuscate`, `extractPayload`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `request`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (25 results)
  - `POST https://graphql.anilist.co` → 200
