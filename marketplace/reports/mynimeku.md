# MyNimeKu (`mynimeku`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | typescript |
| Version | 1.4.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `20765732a4b128a0aaab888c58cdca5889cdd3916666294d00dd2001f5633357` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `Number`, `RegExp`, `Set`, `String`, `URL`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `constructor`, `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.mynimeku.com`

## Runtime verification

- Methods at runtime: `findEpisodeServer`, `findEpisodes`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (7 results)
  - `GET https://www.mynimeku.com/` → 200
  - `POST https://www.mynimeku.com/wp-admin/admin-ajax.php` → 200
