# MyNimeKu (Manga) (`mynimekumanga`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.2.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: Provider lacks getSettings |
| Payload SHA-256 | `cfc30ce7193980eaee3f28f744514754a25cbb5cbcca2e3be291fd932d900198` |

## Findings

- Provider lacks getSettings; those calls fail, as they do in Seanime

## Static analysis

- Host globals: `Error`, `Set`, `encodeURIComponent`, `fetch`, `parseFloat`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSearchNonce`, `search`
- Placeholders: none
- Domains: `www.mynimeku.com`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSearchNonce`, `search`
- getSettings: not reached or invalid
