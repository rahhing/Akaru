# NonTonAnime (`nontonanime`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.0 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `0abfb962a2baec805669fceb229cf22db3b4ae9f173dc7f18b9f8f25ee5ab74b` |

## Findings

None.

## Static analysis

- Host globals: `JSON`, `Map`, `Number`, `RegExp`, `String`, `URL`, `console`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `constructor`, `decodeBase64`, `decodeHtml`, `extractAttribute`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `resolveEmbed`, `search`
- Placeholders: none
- Domains: `geo.dailymotion.com`, `rumble.com`, `www.nontonanimeid.my.id`

## Runtime verification

- Methods at runtime: `decodeBase64`, `decodeHtml`, `extractAttribute`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `resolveEmbed`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `GET https://www.nontonanimeid.my.id/search?q=One%20Piece` → 200
