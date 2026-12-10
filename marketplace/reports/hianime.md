# HiAnime (`hianime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.3 |
| Upstream tags | working: false, broken: false, deprecated: true |
| Compatibility | compatible |
| Decision | excluded: deprecated upstream |
| Payload SHA-256 | `f4de84df7740af06cfc171a86fb2a28be9b0698daaccd9fa3f8814f9eb039ec0` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `Math`, `RegExp`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: `domain`
- Domains: `ac-api.ofchaos.com`, `megacloud.club`
