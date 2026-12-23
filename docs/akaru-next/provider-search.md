# Search

The Search page, Spotlight and the advanced search are described in
[6.6.8](6-interface-and-experience.md#668-search) and
[6.5.15](6-interface-and-experience.md#6515-spotlight). This page lists who answers a search.

| Source | Answers | Filters |
|---|---|---|
| Library | Titles on this device and synced servers, at once | All that the stored title data can check |
| Media servers | A typed title, on every connected Plex, Jellyfin and Emby server | Checked on the found titles |
| AniList anime and manga | A typed title, or any filter without one | All, sent with the request |
| Music | A typed name, artists and albums of servers with music | Year |
| Requests | A typed title, when Seerr is set up | Year and score |
| Extensions | A typed name of an installed extension | None |

A title counts as "in my library" as soon as a synced server or this device holds it, even before its
episodes are loaded. Only "on this device" and a single server ask for the loaded sources.

Plex always mixes episodes into show results, so Akaru asks it for more until the page is full, the
server has no more, or 768 results were read.

AniList requests follow the profile's setting for adult titles.
