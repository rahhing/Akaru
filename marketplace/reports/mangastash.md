# MangaStash (`mangastash`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.1 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `73fd874fb692fab26b9c3bada621384e77e1d5b35469a6be837ed0d1502df4ad` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `Number`, `RegExp`, `Set`, `String`, `URL`, `console`, `fetch`, `parseInt`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `fetchHTML`, `findChapterPages`, `findChapters`, `getSettings`, `pageHeaders`, `search`
- Placeholders: none
- Domains: `mangastash.org`

## Runtime verification

- Methods at runtime: `fetchHTML`, `findChapterPages`, `findChapters`, `getSettings`, `pageHeaders`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (16 results)
  - `GET https://mangastash.org/search?q=One+Piece` → 200
