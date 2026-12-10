# DonghuaStream (`donghuastream`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `9b16c9f75ef9aec40ce7efa4835586cb2cae006ffe5b327e1c4698512e8b7764` |

## Findings

None.

## Static analysis

- Host globals: `Buffer`, `Error`, `JSON`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: `Buffer.from`
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `scrapeDailymotion`, `scrapeRumble`, `search`
- Placeholders: none
- Domains: `donghuastream.org`, `geo.dailymotion.com`, `rumble.com`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `scrapeDailymotion`, `scrapeRumble`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; the extension reported: Error: No anime found)
  - `GET https://donghuastream.org/?s=One%20Piece` → 200
