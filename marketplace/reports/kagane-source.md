# Kagane (`kagane-source`)

| | |
|---|---|
| Kind | custom-source |
| Language | typescript |
| Version | 1.0.2 |
| Upstream tags | working: false, broken: true, deprecated: false |
| Compatibility | compatible |
| Decision | excluded: tagged broken upstream and the live check was not run |
| Payload SHA-256 | `59eba7f64331a3875f34ea5c61709e9f9f002b9415ecc033f48b7b02f4f8b87e` |

## Findings

None.

## Static analysis

- Host globals: `$store`, `Array`, `JSON`, `Math`, `console`, `fetch`
- Host API paths: `$store.get`, `$store.set`
- Provider methods: `getManga`, `getMangaDetails`, `getSettings`, `hashUUID`, `listManga`, `mapFormat`, `mapStatus`
- Placeholders: none
- Domains: `kagane.org`, `yuzuki.kagane.org`

## Runtime verification

- Methods at runtime: `getManga`, `getMangaDetails`, `getSettings`, `hashUUID`, `listManga`, `mapFormat`, `mapStatus`
- getSettings: valid
