# Tomato (`tomato`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `907b59255b6ddeaa26addb72c13ec4b3e680f72d0a671b07724fe0bc355a2535` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `String`, `fetch`
- Host API paths: none
- Provider methods: `authHeaders`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `requireToken`, `search`
- Placeholders: `token`
- Domains: `edge.betomato.com`, `prod-api.tomatoanimes.com`

## Runtime verification

- Methods at runtime: `authHeaders`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `requireToken`, `search`
- getSettings: valid
- Live `search("One Piece")`: needs-configuration (0 results; the extension needs user configuration before it can search)
