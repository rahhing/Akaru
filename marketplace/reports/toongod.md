# Toongod (`toongod`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.5 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `0a11acb4bde2f4c7a7e5e13c0aa70a792b61fba6c34ddce19d3defcf1996d57c` |

## Findings

None.

## Static analysis

- Host globals: `JSON`, `LoadDoc`, `URL`, `console`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `getValidSessionHeaders`, `safeFetch`, `search`, `stringToBool`
- Placeholders: `proxyBypassUrl`, `useProxyBypass`
- Domains: `www.toongod.org`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `getValidSessionHeaders`, `safeFetch`, `search`, `stringToBool`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `POST http://127.0.0.1:8191/v1` → failed: address 127.0.0.1 is not reachable by extensions
  - `GET https://www.toongod.org/?s=One+Piece&post_type=wp-manga` → 403, bot challenge
