# Taiyo (`taiyo`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as http-error: POST https://meilisearch.taiyo.moe/multi-search answered 503 |
| Payload SHA-256 | `f444ba9030482bb4e31f82c664a4ed2d8fd267131d974dd0e6ee03a4880eb552` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Date`, `JSON`, `Set`, `String`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `cdn.taiyo.moe`, `meilisearch.taiyo.moe`, `taiyo.moe`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: http-error (0 results; POST https://meilisearch.taiyo.moe/multi-search answered 503)
  - `POST https://meilisearch.taiyo.moe/multi-search` → 503
