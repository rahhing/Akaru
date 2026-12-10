# AnimeX (`animex-online-streaming`)

| | |
|---|---|
| Kind | onlinestream-provider |
| Language | javascript |
| Version | 1.0.21 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `26a9466e1d6bde51d2bea5296973f95649180c8f21995ff654611b5d8c9cfe69` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Boolean`, `Date`, `Error`, `JSON`, `Math`, `Number`, `Object`, `Promise`, `String`, `console`, `decodeURIComponent`, `encodeURIComponent`, `fetch`
- Host API paths: none
- Provider methods: `absoluteUrl`, `buildPlaybackHeaders`, `cleanText`, `constructor`, `fetchBefore`, `findEpisodeServer`, `findEpisodes`, `getJSON`, `getServers`, `getSettings`, `getSources`, `graphql`, `isHlsSource`, `normalizeProviderId`, `normalizeServer`, `normalizeSubtitleTracks`, `orderProviders`, `probeHlsSource`, `providerIds`, `raceProviders`, `resolveCandidate`, `search`, `selectHealthyProvider`, `serverProviders`, `sourcePayload`
- Placeholders: none
- Domains: `animex.one`, `graphql.animex.one`, `pp.animex.one`, `zokoanime.video`

## Runtime verification

- Methods at runtime: `absoluteUrl`, `buildPlaybackHeaders`, `cleanText`, `fetchBefore`, `findEpisodeServer`, `findEpisodes`, `getJSON`, `getServers`, `getSettings`, `getSources`, `graphql`, `isHlsSource`, `normalizeProviderId`, `normalizeServer`, `normalizeSubtitleTracks`, `orderProviders`, `probeHlsSource`, `providerIds`, `raceProviders`, `resolveCandidate`, `search`, `selectHealthyProvider`, `serverProviders`, `sourcePayload`
- getSettings: valid
- Live `search("One Piece")`: results (25 results)
  - `POST https://graphql.animex.one/graphql` → 200
