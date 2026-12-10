# Anime Nexus (`animenexus`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 0.5.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as unreachable: address 127.0.0.1 is not reachable by extensions |
| Payload SHA-256 | `a090a8e8aeb4fbf3a5a8725118c05c84268297b5ee2f35af4150e9caefd8f131` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `Array`, `Number`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `findEpisodeServer`, `findEpisodes`, `getSettings`, `helper`, `json`, `search`, `uuid`
- Placeholders: none
- Domains: `anime.nexus`, `api.anime.nexus`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `helper`, `json`, `search`, `uuid`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; address 127.0.0.1 is not reachable by extensions)
  - `GET http://127.0.0.1:3000/api/catalogue?path=%2Fapi%2Fanime%2Fshows%3Fsearch%3DOne%2520Piece%26sortBy%3Dname%2520asc%26page%3D1%26includes%255B%255D%3Dposter%26includes%255B%255D%3Dgenres%26hasVideos%3D1` → failed: address 127.0.0.1 is not reachable by extensions
