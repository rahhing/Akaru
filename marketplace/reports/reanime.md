# Reanime (`reanime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `1421dcac29e7cea2a0be14d57a1b32255bb36c3c16ed73e89b23955ff37980a9` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `String`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `headers`, `parseId`, `search`, `syntheticEpisodes`
- Placeholders: `apiKey`, `proxyUrl`
- Domains: `reanime.sharky.systems`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `headers`, `parseId`, `search`, `syntheticEpisodes`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
