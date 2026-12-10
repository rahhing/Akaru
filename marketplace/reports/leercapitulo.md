# LeerCapitulo (`leercapitulo`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.1.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as http-error: GET https://www.leercapitulo.co/search-autocomplete?term=One%20Piece answered 404 |
| Payload SHA-256 | `ff237d979f5f0a46582902831a2736c15514e1c075e993ef9599339d8a1f855d` |

## Findings

None.

## Static analysis

- Host globals: `Boolean`, `Buffer`, `Map`, `String`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: `Buffer.from`
- Provider methods: `decodeArrayData`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `www.leercapitulo.co`

## Runtime verification

- Methods at runtime: `decodeArrayData`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; GET https://www.leercapitulo.co/search-autocomplete?term=One%20Piece answered 404)
  - `GET https://www.leercapitulo.co/search-autocomplete?term=One%20Piece` → 404
