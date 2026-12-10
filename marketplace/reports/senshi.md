# Senshi (`senshi`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.0 |
| Upstream tags | working: false, broken: false, deprecated: true |
| Compatibility | compatible |
| Decision | excluded: deprecated upstream |
| Payload SHA-256 | `8e7e071dee99ddae7f48d51667acbca93f2d7a76e78d33062f00d26483bf0c2f` |

## Findings

None.

## Static analysis

- Host globals: `JSON`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `s.vidcloud.se`, `senshi-proxy.vercel.app`, `senshi.to`
