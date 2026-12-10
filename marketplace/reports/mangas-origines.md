# Mangas Origines (`mangas-origines`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.4 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `50a4968a96dead9030a0ab3a28d1266c2714f4f9997051231abc771dc14ddd54` |

## Findings

- Provider lacks search, findChapters, findChapterPages, getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `LoadDoc`, `Number`, `URLSearchParams`, `arguments`, `fetch`, `parseFloat`, `parseInt`
- Host API paths: none
- Provider methods: `constructor`
- Placeholders: none
- Domains: `mangas-origines.fr`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `parseChapterDate`, `parseChapters`, `parsePages`, `search`, `toMangaSlug`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
  - `POST https://mangas-origines.fr/wp-admin/admin-ajax.php` → 200
