# Animeya (`animeya`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `d48072c63ce0a70d80eace0e4f80905479fc9a07da0963eff2d10d4288bb7e85` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Math`, `Number`, `Promise`, `String`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `absolute`, `constructor`, `decode`, `decodeCipher`, `eligible`, `encode`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `mediaType`, `request`, `resolve`, `rpc`, `search`, `unpack`, `variant`, `video`
- Placeholders: none
- Domains: `animeya.cc`, `megaplay.buzz`, `new.vidnest.fun`, `play.echovideo.ru`

## Runtime verification

- Methods at runtime: `absolute`, `decode`, `decodeCipher`, `eligible`, `encode`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `mediaType`, `request`, `resolve`, `rpc`, `search`, `unpack`, `variant`, `video`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://animeya.cc/api/trpc/media.getMediasWithPaginationAndFilters?input=%7B%22json%22%3A%7B%22page%22%3A1%2C%22pageSize%22%3A50%2C%22skipInitialData%22%3Atrue%2C%22filters%22%3A%7B%22search%22%3A%22One%20Piece%22%2C%22type%22%3A%22ANIME%22%2C%22year%22%3A1999%7D%2C%22keys%22%3A%5B%22id%22%2C%22idAnilist%22%2C%22slug%22%2C%22title%22%2C%22coverImage%22%2C%22description%22%2C%22episodes%22%2C%22format%22%2C%22seasonYear%22%2C%22status%22%5D%7D%7D` → 200
