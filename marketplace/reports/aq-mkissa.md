# MKissa (`aq-mkissa`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 0.1.5 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `915434c600da63a8dafaf1dba0e414deeffd4c3b8ab96fb85e52cf4885b4585a` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$store`, `Array`, `Date`, `Error`, `JSON`, `Math`, `Number`, `Object`, `Set`, `String`, `decodeURIComponent`, `encodeURIComponent`, `escape`, `fetch`, `parseInt`, `undefined`, `unescape`
- Host API paths: `$store.get`, `$store.remove`, `$store.set`
- Provider methods: `aaReq`, `aesBlock`, `aesKeys`, `b64dec`, `b64enc`, `boot`, `buildSubs`, `cfg`, `decodeEntities`, `fail`, `findEpisodeServer`, `findEpisodes`, `gcm`, `getSettings`, `gmul`, `gql`, `guarded`, `hex`, `hmac`, `isNonDialogue`, `net`, `normTitle`, `open`, `page`, `pickBest`, `plain`, `rank`, `readCache`, `relayToken`, `reportError`, `resolve`, `result`, `search`, `sha256`, `sim`, `trackScore`, `unhex`, `unhexBytes`, `uniq`, `utf8`, `writeCache`
- Placeholders: none
- Domains: `api.mkissa.net`, `filelotion.fyi`, `mkissa.to`, `ok.ru`, `www.mp4upload.com`

## Runtime verification

- Methods at runtime: `aaReq`, `aesBlock`, `aesKeys`, `b64dec`, `b64enc`, `boot`, `buildSubs`, `cfg`, `decodeEntities`, `fail`, `findEpisodeServer`, `findEpisodes`, `gcm`, `getSettings`, `gmul`, `gql`, `guarded`, `hex`, `hmac`, `isNonDialogue`, `net`, `normTitle`, `open`, `page`, `pickBest`, `plain`, `rank`, `readCache`, `relayToken`, `reportError`, `resolve`, `result`, `search`, `sha256`, `sim`, `trackScore`, `unhex`, `unhexBytes`, `uniq`, `utf8`, `writeCache`
- getSettings: valid
- Live `search("One Piece")`: results (1 results)
  - `POST https://api.mkissa.net/api` → 200
