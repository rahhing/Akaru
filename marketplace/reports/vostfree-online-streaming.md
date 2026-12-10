# FR | Vostfree (`vostfree-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: address 127.0.0.1 is not reachable by extensions |
| Payload SHA-256 | `5ed2e1ebde1f104c303a8d025ccc130549d22a4f9c7320285c858d7909ead70f` |

## Findings

None.

## Static analysis

- Host globals: `LoadDoc`, `console`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `uqload.io`, `video.sibnet.ru`, `vostfree.ws`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; address 127.0.0.1 is not reachable by extensions)
  - `GET http://127.0.0.1:43211/api/v1/proxy?url=https%3A%2F%2Fvostfree.ws%2Findex.php%3Fdo%3Dsearch%26subaction%3Dsearch%26story%3DOne%2520Piece` → failed: address 127.0.0.1 is not reachable by extensions
