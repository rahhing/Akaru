# French Stream (`french-stream`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.2.5 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `260a2b27d81784645b15900cc64eb708b1ca2d23a02df01b6a996710d05978ff` |

## Findings

None.

## Static analysis

- Host globals: `$sleep`, `Date`, `JSON`, `LoadDoc`, `Map`, `Math`, `Number`, `Object`, `Promise`, `Set`, `URLSearchParams`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`, `fetchEpisodesData`, `findEpisodeServer`, `findEpisodes`, `getMovieServers`, `getSettings`, `getTvServers`, `search`
- Placeholders: none
- Domains: `french-stream.net`

## Runtime verification

- Methods at runtime: `cacheEpisodes`, `fetchEpisodesData`, `findEpisodeServer`, `findEpisodes`, `getMovieServers`, `getSettings`, `getTvServers`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (23 results)
  - `POST https://french-stream.net/engine/ajax/search.php` → 200
