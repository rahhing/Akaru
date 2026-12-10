# Uchuujin Projects (`uchuujin-projects`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `05f12d95fce196e69ff849cef534a2a37bb7ac67012f5e33042eb85eef5f34ec` |

## Findings

None.

## Static analysis

- Host globals: `FormData`, `JSON`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `uchuujinmangas.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `POST https://uchuujinmangas.com/wp-admin/admin-ajax.php` → 200
