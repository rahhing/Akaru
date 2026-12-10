# Miruro (`miruro-v2`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.6 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: Error: Miruro search: Miruro rejected the request (https://miruro.cx: HTTP 403 <!DOCTYPE html> <!--[if lt IE 7]> <html class="no-js ie6 oldie" lang="en-US"> <![endif]--> <!--[if IE 7]> <html class="no-js ie7 oldie" lang="en-US"> <![endif]--> <!--[if IE 8]> <html class="no-). |
| Payload SHA-256 | `f6802cae3fe653d4ed3b5eb9468a358c1ebe1ab964aca8fa1449ea8cdef85f5a` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Error`, `JSON`, `Map`, `Number`, `Object`, `String`, `Uint8Array`, `decodeURIComponent`, `encodeURIComponent`, `fetch`, `undefined`
- Host API paths: none
- Provider methods: `_findEpisodeServer`, `_findEpisodes`, `_search`, `body`, `bytes`, `constructor`, `contentType`, `decode`, `encode`, `error`, `errorText`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `gunzip`, `headerName`, `headers`, `hosts`, `inflate`, `json`, `key`, `mediaType`, `playback`, `problem`, `providerId`, `providerLabel`, `query`, `request`, `search`, `sources`, `subtitles`, `title`, `utf8`, `utf8Bytes`, `xor`
- Placeholders: none
- Domains: `miruro.cx`, `www.miruro.bz`, `www.miruro.ru`, `www.miruro.to`, `www.miruro.tv`

## Runtime verification

- Methods at runtime: `_findEpisodeServer`, `_findEpisodes`, `_search`, `body`, `bytes`, `contentType`, `decode`, `encode`, `error`, `errorText`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `gunzip`, `headerName`, `headers`, `hosts`, `inflate`, `json`, `key`, `mediaType`, `playback`, `problem`, `providerId`, `providerLabel`, `query`, `request`, `search`, `sources`, `subtitles`, `title`, `utf8`, `utf8Bytes`, `xor`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; Error: Miruro search: Miruro rejected the request (https://miruro.cx: HTTP 403 <!DOCTYPE html> <!--[if lt IE 7]> <html class="no-js ie6 oldie" lang="en-US"> <![endif]--> <!--[if IE 7]> <html class="no-js ie7 oldie" lang="en-US"> <![endif]--> <!--[if IE 8]> <html class="no-).)
  - `GET https://miruro.cx/api/v1/anime?q=One%20Piece&limit=15&season_year=1999` → 403, bot challenge
