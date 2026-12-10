# Mangas.in (`mangas-in`)

| | |
|---|---|
| Kind | manga-provider |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `c835de90f8f7bebf540bd6b8893220284d006c70b6e6cfb8af3a745766fbd391` |

## Findings

None.

## Static analysis

- Host globals: `JSON`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `curly-haze-60fa.branrgx.workers.dev`, `m440.in`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://m440.in/search/?q=One%20Piece` → 403, bot challenge
