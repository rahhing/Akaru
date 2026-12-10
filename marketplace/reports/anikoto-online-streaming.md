# EN | Anikoto (`anikoto-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | requires-browser |
| Decision | excluded: compatibility level is requires-browser |
| Payload SHA-256 | `5ece4f75a9d2ffb1122eaee183335f148f52c78c16653d0d46ad8369c4050676` |

## Findings

- drives a headless browser through ChromeDP

## Static analysis

- Host globals: `$scannerUtils`, `Array`, `ChromeDP`, `Error`, `JSON`, `LoadDoc`, `Object`, `Set`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: `$scannerUtils.findBestMatch`, `ChromeDP.newBrowser`
- Provider methods: `doFetch`, `extractSlug`, `extractViaChromedp`, `extractVideoSources`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `parseM3u8`, `search`
- Placeholders: none
- Domains: `anikoto.cz`, `vidwish.live`
