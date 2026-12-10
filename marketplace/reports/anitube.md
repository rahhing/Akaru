# AniTube (`anitube`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `1e93deb98b8d67c3c0a837b0fcb79ad9a9be0ab760e8598c1f7446e75cb2b56e` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `RegExp`, `String`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`, `unPack`
- Placeholders: none
- Domains: `anitube.zip`, `api.anivideo.net`, `www.anitube.news`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`, `unPack`
- getSettings: valid
- Live `search("One Piece")`: results (4 results)
  - `GET https://www.anitube.news/?s=One%20Piece` → 200
