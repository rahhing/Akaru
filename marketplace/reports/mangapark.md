# MangaPark (`mangapark`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.3 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: request to https://mangapark.io/apo/ failed: error sending request for url (https://mangapark.io/apo/): client error (Connect): invalid peer certificate: UnknownIssuer |
| Payload SHA-256 | `e18ce244821562b06c653d57c247bfe2ad38a9a440a27de26a0dfce28c3f08f9` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `Error`, `JSON`, `console`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `buildUrl`, `findChapterPages`, `findChapters`, `getSettings`, `graphqlRequest`, `parseChapterNumber`, `search`
- Placeholders: none
- Domains: `mangapark.io`

## Runtime verification

- Methods at runtime: `buildUrl`, `findChapterPages`, `findChapters`, `getSettings`, `graphqlRequest`, `parseChapterNumber`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://mangapark.io/apo/ failed: error sending request for url (https://mangapark.io/apo/): client error (Connect): invalid peer certificate: UnknownIssuer)
  - `POST https://mangapark.io/apo/` → failed: request to https://mangapark.io/apo/ failed: error sending request for url (https://mangapark.io/apo/): client error (Connect): invalid peer certificate: UnknownIssuer
