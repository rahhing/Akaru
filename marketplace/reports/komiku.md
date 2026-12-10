# Komiku (`komiku`)

| | |
|---|---|
| Kind | manga-provider |
| Language | javascript |
| Version | 1.0.0 |
| Upstream tags | working: false, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: live search ended as bot-challenge: the site answered with a bot-protection challenge |
| Payload SHA-256 | `9783eb6b10c264b75fad16a40fddfb0f4b89614db8d56299cbb3b6f98bef4b19` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `LoadDoc`, `Set`, `console`, `encodeURIComponent`, `fetch`, `parseFloat`, `undefined`
- Host API paths: none
- Provider methods: `constructor`, `findChapterPages`, `findChapters`, `getSettings`, `search`
- Placeholders: none
- Domains: `api.komiku.org`, `komiku.org`

## Runtime verification

- Methods at runtime: `findChapterPages`, `findChapters`, `getSettings`, `search`
- getSettings: valid
- Live `search("One Piece")`: bot-challenge (0 results; the site answered with a bot-protection challenge)
  - `GET https://api.komiku.org/?post_type=manga&s=One%20Piece` → 403, bot challenge
