# EN | HentaiHaven (18+) (`hentaihaven-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.0 |
| Upstream tags | working: false, broken: true, deprecated: true |
| Compatibility | requires-browser |
| Decision | excluded: compatibility level is requires-browser |
| Payload SHA-256 | `45319fa2b7d63a105742301f54f741d1474ac75fd3032a35493aa6bef2b6b7fa` |

## Findings

- drives a headless browser through ChromeDP

## Static analysis

- Host globals: `Boolean`, `Buffer`, `ChromeDP`, `JSON`, `LoadDoc`, `Object`, `Promise`, `Set`, `console`, `encodeURIComponent`, `fetch`, `parseInt`, `undefined`
- Host API paths: `Buffer.from`, `ChromeDP.newBrowser`
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `hentaihaven.xxx`, `octopusmanifest.org`
