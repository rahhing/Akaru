# MangaDot (`dipland-mangadot`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 2.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as http-error: TypeError: cannot convert 'null' or 'undefined' to object |
| Payload SHA-256 | `f6f2886a7e5b148aace9939c7923a09f5ff72662f54d45a1521ea77d3d1b5b4c` |

## Findings

None.

## Static analysis

- Host globals: `$getUserPreference`, `$store`, `Date`, `Error`, `JSON`, `URLSearchParams`, `console`, `fetch`, `undefined`
- Host API paths: `$store.get`, `$store.remove`, `$store.set`
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `now`, `readCache`, `refreshCF`, `search`, `writeCache`
- Placeholders: none
- Domains: `mangadot.net`, `mangaproxy.dipped.dev`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `now`, `readCache`, `refreshCF`, `search`, `writeCache`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; TypeError: cannot convert 'null' or 'undefined' to object)
  - `GET https://mangaproxy.dipped.dev/mangadot` → 502
