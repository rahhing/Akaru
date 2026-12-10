# nhentai (`nhentai`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `675d3b929a43819a0b2e76389ac6bd8f136c7fde1a53172efeaa00e8c052c615` |

## Findings

None.

## Static analysis

- Host globals: `Error`, `fetch`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getHeaders`, `getSettings`, `search`
- Placeholders: `api-key`
- Domains: `i.nhentai.net`, `nhentai.net`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getHeaders`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: empty (0 results; no results)
