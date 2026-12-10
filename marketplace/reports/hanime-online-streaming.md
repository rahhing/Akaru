# EN | hanime.tv (18+) (broken) (`hanime-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.2.5 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check failed: request to https://search.htv-services.com failed: error sending request for url (https://search.htv-services.com/): client error (Connect): dns error: error resolving DNS: lookup of search.htv-services.com failed: failed to lookup address information: Name or service not known |
| Payload SHA-256 | `2686c497015e300ddb392f53fe250e4b390065f6ade7a8b523d69366a8ad0857` |

## Findings

- references globals the host does not define: __dirname

## Static analysis

- Host globals: `Array`, `JSON`, `Math`, `Promise`, `Set`, `String`, `__dirname`, `console`, `fetch`, `setTimeout`
- Host API paths: none
- Provider methods: `fetchSearchResults`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `getSignature`, `search`
- Placeholders: none
- Domains: `cached.freeanimehentai.net`, `hanime.tv`, `player.hanime.tv`, `search.htv-services.com`

## Runtime verification

- Methods at runtime: `fetchSearchResults`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `getSignature`, `search`
- getSettings: valid
- Live `search("One Piece")`: unreachable (0 results; request to https://search.htv-services.com failed: error sending request for url (https://search.htv-services.com/): client error (Connect): dns error: error resolving DNS: lookup of search.htv-services.com failed: failed to lookup address information: Name or service not known)
  - `POST https://search.htv-services.com` → failed: request to https://search.htv-services.com failed: error sending request for url (https://search.htv-services.com/): client error (Connect): dns error: error resolving DNS: lookup of search.htv-services.com failed: failed to lookup address information: Name or service not known
