# WeebCentral (`weebcentral`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.1 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `b77f2db735a5abe967068e85054930d0ca75bcf990f973edf04aea65daaece62` |

## Findings

None.

## Static analysis

- Host globals: `LoadDoc`, `String`, `URLSearchParams`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `fetch`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `weebcentral.com`

## Runtime verification

- Methods at runtime: `fetch`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: results (5 results)
  - `POST https://weebcentral.com/search/simple?location=main` → 200
