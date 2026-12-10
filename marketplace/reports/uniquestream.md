# UniqueStream (`uniquestream`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `6c0845d7e5cb5e5de6f709132b7f725524a53b6a5dd7d375bc5c69a380ede9c9` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `String`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `headers`, `parseId`, `search`
- Placeholders: `apiKey`, `proxyUrl`
- Domains: `uniquestream.sharky.systems`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `headers`, `parseId`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (37 results)
  - `GET https://uniquestream.sharky.systems/api/search?query=One%20Piece` → 200
