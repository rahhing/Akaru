# FR | ToonAnime (`toonanime-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.4 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: TypeError: cannot convert 'null' or 'undefined' to object |
| Payload SHA-256 | `0ac1f9c4d3735bb369b14ba37987a41fc24ba8984f63cf5ae8e2e329aa030ee5` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `JSON`, `LoadDoc`, `Object`, `URLSearchParams`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `FetchServerHandler`, `FetchUrlCDN1`, `FetchUrlSibnet`, `FetchUrlVidCDN`, `FetchUrlVidM`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `api2.toonanime.biz`, `video.sibnet.ru`, `www.toonanime.biz`

## Runtime verification

- Methods at runtime: `FetchServerHandler`, `FetchUrlCDN1`, `FetchUrlSibnet`, `FetchUrlVidCDN`, `FetchUrlVidM`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: failed (0 results; TypeError: cannot convert 'null' or 'undefined' to object)
  - `GET https://api2.toonanime.biz/filter?keyword=One+Piece&cat=Anime+VOSTFR&status=all&genre=&order=default&year=all&limit=21` → 200
