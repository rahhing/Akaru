# AnimeUnity (`AnimeUnity`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.1.3 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: request to https://www.animeunity.so failed: error sending request for url (https://www.animeunity.so/): client error (Connect): tls handshake eof |
| Payload SHA-256 | `54a3fc874ec355556fdbd21d63ec31b63b8fd6c169c8a401fa1ac42e709a3dcf` |

## Findings

- evaluates code at runtime (eval or new Function)

## Static analysis

- Host globals: `$scannerUtils`, `$sleep`, `Array`, `Boolean`, `Date`, `Error`, `Function`, `JSON`, `LoadDoc`, `Math`, `Number`, `URLSearchParams`, `console`, `fetch`
- Host API paths: `$scannerUtils.buildSearchQuery`, `$scannerUtils.buildSmartSearchTitles`, `$scannerUtils.sanitizeQuery`
- Provider methods: `_getAnimeEpisodes`, `_makeRequest`, `_postSearch`, `_sanitizeTitle`, `_updateCookies`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: `baseUrl`, `origin`, `referrer`
- Domains: `vixcloud.co`

## Runtime verification

- Methods at runtime: `_getAnimeEpisodes`, `_makeRequest`, `_postSearch`, `_sanitizeTitle`, `_updateCookies`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://www.animeunity.so failed: error sending request for url (https://www.animeunity.so/): client error (Connect): tls handshake eof)
  - `GET https://www.animeunity.so` → failed: request to https://www.animeunity.so failed: error sending request for url (https://www.animeunity.so/): client error (Connect): tls handshake eof
  - `POST https://www.animeunity.so/archivio/get-animes` → failed: request to https://www.animeunity.so/archivio/get-animes failed: error sending request for url (https://www.animeunity.so/archivio/get-animes): client error (Connect): tls handshake eof
