# Bokugents (`bokugents`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.4 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `9f22e8e6b64b55e079ab1ca14862badc085aadabb81433197394a81f859f73f8` |

## Findings

None.

## Static analysis

- Host globals: `Date`, `FormData`, `JSON`, `LoadDoc`, `URL`, `console`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `getValidSessionHeaders`, `safeFetch`, `search`, `stringToBool`
- Placeholders: `proxyBypassUrl`, `useProxyBypass`
- Domains: `bokugents.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `getValidSessionHeaders`, `safeFetch`, `search`, `stringToBool`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `POST http://127.0.0.1:8191/v1` → failed: address 127.0.0.1 is not reachable by extensions
  - `POST https://bokugents.com/wp-admin/admin-ajax.php` → 403, bot challenge
