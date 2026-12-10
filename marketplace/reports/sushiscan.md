# SushiScan (`sushiscan`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `8f6b4343ee08c63fb45d3fb019810b340bb99d7602f28e01957a08ddd79780ac` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `FormData`, `JSON`, `LoadDoc`, `URL`, `console`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `getValidSessionHeaders`, `safeFetch`, `search`, `stringToBool`
- Placeholders: `proxyBypassUrlSushiScan`, `useProxyBypassSushiScan`
- Domains: `sushiscan.net`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `getValidSessionHeaders`, `safeFetch`, `search`, `stringToBool`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `POST http://127.0.0.1:8191/v1` → failed: address 127.0.0.1 is not reachable by extensions
  - `POST https://sushiscan.net/wp-admin/admin-ajax.php` → 403, bot challenge
