# Shiro (`shiro`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.1.2 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | requires-browser |
| Decision | excluded: compatibility level is requires-browser |
| Payload SHA-256 | `944725e4627e910e91778eff61a3520389c149e5611b321c676fec6e71feb097` |

## Findings

- drives a headless browser through ChromeDP

## Static analysis

- Host globals: `Array`, `Boolean`, `ChromeDP`, `Error`, `JSON`, `Number`, `Object`, `String`, `URL`, `console`, `fetch`, `undefined`
- Host API paths: `ChromeDP.newBrowser`
- Provider methods: `absoluteUrl`, `anilistRequest`, `constructor`, `extractCookie`, `findEpisodeServer`, `findEpisodes`, `getCookieWithBrowser`, `getSetCookieHeader`, `getSettings`, `normalizeServer`, `parseEpisodeId`, `request`, `search`, `slugify`, `sourceType`, `variantServer`
- Placeholders: none
- Domains: `anv.to`, `graphql.anilist.co`
