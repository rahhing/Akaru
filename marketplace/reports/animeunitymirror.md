# AnimeUnity (Mirror) (`animeunitymirror`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `5e0a89edfa34d8a41a845892a69a4eca636e92d98461fac6bf1a833b395371cb` |

## Findings

None.

## Static analysis

- Host globals: `Buffer`, `Error`, `atob`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: `Buffer.from`
- Provider methods: `base64Decode`, `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `animeunity.ch`

## Runtime verification

- Methods at runtime: `base64Decode`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (2 results)
  - `GET https://animeunity.ch/?s=One%20Piece` → 200
