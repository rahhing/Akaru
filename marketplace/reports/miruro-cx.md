# Miruro (`miruro-cx`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 0.1.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | requires-browser |
| Decision | excluded: compatibility level is requires-browser |
| Payload SHA-256 | `2c9a85c99e52145fcd893dd8488fa223ab82f875275ec00932b8d62de731c98b` |

## Findings

- drives a headless browser through ChromeDP
- references globals the host does not define: module

## Static analysis

- Host globals: `Array`, `Boolean`, `ChromeDP`, `Date`, `Error`, `JSON`, `Map`, `Number`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `module`
- Host API paths: `ChromeDP.newBrowser`
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `graphql.anilist.co`, `www.miruro.cx`
