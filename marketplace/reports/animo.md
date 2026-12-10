# Animo (`animo`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: true |
| Compatibility | compatible |
| Decision | excluded: deprecated upstream |
| Payload SHA-256 | `e6adcc9175f2dbd51c1cccfeb7b669a8bc1ced30d62511f420dd3ede4326b3af` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `JSON`, `LoadDoc`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `4animo.xyz`, `api.kryzox.xyz`, `cdn.4animo.xyz`
