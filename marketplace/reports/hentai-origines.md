# Hentai Origines (18+) (`hentai-origines`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `a51e1a819a4aa2e4c7cad7c980170bdcba07aad5a5a977e73e8db60d46a82360` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `LoadDoc`, `Number`, `URLSearchParams`, `arguments`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`
- Placeholders: none
- Domains: `hentai-origines.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `parseChapterDate`, `parseChapters`, `parsePages`, `search`, `toMangaSlug`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `POST https://hentai-origines.com/wp-admin/admin-ajax.php` → 200
