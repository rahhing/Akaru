# Provider caching

Akaru loads data on demand and keeps a small in-memory cache for repeated reads.
Simultaneous requests for the same cacheable AniList query or media-server
catalogue page reuse the first successful result. Playback, progress reports,
account sync and writes still use their own live paths.

| Data | Reuse before checking the provider | Saved between launches |
| --- | --- | --- |
| Public AniList title details and My Lists card metadata | 24 hours | Yes |
| AniList Discover and Manga trending | 6 hours | Yes |
| Cinemeta popular series and movie releases | 6 hours per catalog, including manual refresh | Yes, reduced release data only |
| Plex Discover shelves | 30 minutes | Yes, per local profile and Plex account |
| Visible Plex Discover artwork | Reuse the requested size in the artwork cache | Yes |
| Cacheable media-server browsing reads | 30 seconds; server changes and successful writes invalidate the cache | No |

Discover’s **Refresh** button bypasses the relevant feed cache. If a normal
Plex Discover load hits a temporary error, it can reuse a saved feed up to
seven days old. Public AniList metadata can use data up to 30 days old when
AniList is rate-limited or temporarily unreachable. The provider cache is
bounded and evicts old entries as it fills. Plex never uses account tokens
as cache keys or falls back to another profile’s feed.
