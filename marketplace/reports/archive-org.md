# Internet Archive (`archive-org`)

| | |
|---|---|
| Kind | anime-torrent-provider |
| Language | typescript |
| Version | 1.0.0 |
| Upstream tags | working: true, broken: false, deprecated: false |
| Compatibility | compatible |
| Decision | included |
| Payload SHA-256 | `8bfafe976372ea2e2ce616b2bd7b5f51284378126b29681932045f7b694e759f` |

## Findings

None.

## Static analysis

- Host globals: `Array`, `Error`, `JSON`, `Math`, `Object`, `Promise`, `String`, `encodeURIComponent`, `fetch`, `parseInt`
- Host API paths: none
- Provider methods: `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- Placeholders: none
- Domains: `api.ani.zip`, `archive.org`, `bt1.archive.org`, `bt2.archive.org`, `graphql.anilist.co`

## Runtime verification

- Methods at runtime: `getLatest`, `getSettings`, `getTorrentInfoHash`, `getTorrentMagnetLink`, `search`, `smartSearch`
- getSettings: valid
- Live `search("One Piece")`: results (77 results)
  - `GET https://archive.org/advancedsearch.php?q=title%3A(one%20AND%20piece)%20AND%20mediatype%3Amovies%20AND%20format%3A%22Archive%20BitTorrent%22%20AND%20-collection%3A(mirrortube%20OR%20social-media-video%20OR%20tiktoks%20OR%20bilibili_videos%20OR%20youtubegraveyard%20OR%20podcasts-video%20OR%20twitchstreams%20OR%20movie_trailers%20OR%20movie_trailers_unsorted%20OR%20vhsopenings%20OR%20speedpaintingvids%20OR%20ytpmv-mad%20OR%20deemphasize%20OR%20vhsvault%20OR%20commercials%20OR%20vipernation-tv)&fl[]=identifier&fl[]=title&fl[]=item_size&fl[]=downloads&fl[]=publicdate&fl[]=btih&fl[]=format&fl[]=collection&rows=100&page=1&output=json&sort[]=downloads%20desc` → 200
