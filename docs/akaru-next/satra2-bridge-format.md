# Satra 2 bridge format

The bridge writes UTF-8 JSON with a `formatVersion` integer, a `sourceSchema` integer carrying the
source Drift schema version, and a `data` object. Version 1 accepts absent section arrays as empty,
nullable fields as absent or JSON `null`, and the documented defaults for older rows. Producers
write Drift epoch timestamps as signed integers in milliseconds. Use JSON numbers for durations
and positions in milliseconds, and keep IDs and file paths as strings. Unknown fields and
versions are errors. Member casing follows the examples in the fixture. [Complete v25 example](../../crates/akaru-export/tests/fixtures/satra2-v25.json)

```json
{
  "formatVersion": 1,
  "sourceSchema": 25,
  "data": {
    "settings": [
      {"key": "enable_hdr", "value": {"type": "bool", "value": true}}
    ]
  }
}
```

| JSON section | Dart export source and normalization |
| --- | --- |
| `profiles` | Drift `Profiles`. Keep IDs and profile metadata. Project `configJson` into `config.kind` and the explicitly typed `local` or `plex_home` fields. A local PIN is represented by `hasLocalPin` only. |
| `connections` | Drift `Connections`. Project each `configJson` into `config.kind` and typed fields for `plex`, `jellyfin` or `emby`. Plex includes server identities and candidate base URLs. Jellyfin and Emby include the server and user identities, primary URL and candidate base URLs. Omit tokens, passwords, client/device identifiers and complete auth responses. Strip query strings, fragments and userinfo from endpoints and stored avatar URLs. |
| `profileConnections` | Drift `ProfileConnections`, projected to profile ID, connection ID, user identifier, default flag and optional last-use timestamp. |
| `settings` | Portable SharedPreferences in `SettingsService.portablePrefs` and `SettingsExportService`. Use `{profileId?, key, value: {type, value}}`. Supported markers are `bool`, `int`, `double`, `string` and `stringList`. Typed Dart JSON preferences that use the `string` marker remain encoded strings. Normalize portable legacy boolean choices to their current enum names. |
| `hiddenLibraries` | Decode the user-scoped `hidden_libraries` JSON string and emit one row per `{profileId, libraryGlobalKey}`. Scope the remaining per-user library preferences to profile IDs in `settings`, stripping the legacy `user_{uuid}_` prefix. |
| `scopedPlayerPreferences` | Decode `scoped_player_pref_values`. Each saved entry becomes `{scopeKey, updatedAt, value: {property, value}}`. Preserve the `library:<globalKey>` or `title:<globalKey>` scope. The timestamps come from Dart's `t` member and values from `v`. Global preference and scope-mode choices remain in `settings`. |
| `localPlayHistory` | Flatten `local_last_played_at` into rows with `globalKey` and `playedAt`. Keep both item and series keys. |
| `offlineProgressQueue` | Drift `OfflineWatchProgress`. Keep row IDs, owner, backend identity, `progress`/`watched`/`unwatched` action, progress and retry count. Previous backend error text can contain server diagnostics and is omitted. |
| `trackerWriteQueues` | Per-profile `TrackerWriteQueue`. Group each existing ordered JSON item list under `{profileId, items}`, preserving the serialized context, coalescing key, progress claim and ISO 8601 watch timestamp. |
| `syncRules`, `syncRuleDownloads` | Drift rules and saved linked downloads. Preserve app-generated IDs, global keys, ownership, filters and link-initialization state. Normalize a legacy empty rule owner to `null`. Include only links to exported rules and downloads. |
| `downloads`, `downloadOwners` | Drift `DownloadedMedia` and its ownership rows. Keep download status as the Drift ordinal (0 through 6), percent progress, size, source version, library and path metadata. Decode `additionalPartPaths` to an array of strings and `null` slots. Omit platform task identifiers and error text. |
| `theme` | `theme_mode` and the optional `custom_theme_palette` as `{mode, customPalette}`. Preserve the six `MonoPalette` slots as `#AARRGGBB` strings. |

Download records use the public `serverId:ratingKey` global identity. The optional `md5Tag` holds
the eight hex digits in Satra 2's `[xxxxxxxx]` filename suffix. It is the first eight hex digits
of the MD5 digest of the UTF-8 global key. The bridge stores absolute paths, relative paths and
Android SAF references as data. File resolution and reassociation are separate app operations.

Omit `hidden_libraries`, `scoped_player_pref_values`, `theme_mode` and `custom_theme_palette` from
`settings` after populating their dedicated sections. Device-local download roots, recovery
preferences and credentials are outside the format.

## Validation and promotion

`Bundle::from_json` checks the version before decoding its sections. `akaru_export::import_in`
validates cross-references, setting scopes and types, URL fields, scoped player values, download
tags and palette colors inside the caller's write transaction. The core importer stages the
validated rows and writes the native records in that transaction. Call
`akaru_core::bridge::import_in` to include promotion in an existing transaction and discard
the transaction on error. The importer reports staged row
counts per section, including one record per tracker profile queue. A repeat with identical
rows reports them as unchanged. Duplicate keys, changed staged rows or conflicting native rows
abort both writes. `akaru_export::read_imported` reads staged records, and
`akaru_core::bridge::promote_staged` promotes the output of the earlier staged-only importer.

Native profiles keep their original IDs. A local PIN flag preserves the lock through a
`profile-pin/<profileId>` secret reference. Unlock requires the verifier in the secret store.
Native connections contain credential-free metadata and profile links. Core stores portable
preferences with their original scopes and types, and seeds native profile settings with the
supported theme and spoiler options. `AppScope::records()` reads the native domain tables.

## Linux first launch

The bridge release writes `satra2-bridge.json` into `$XDG_DATA_HOME/akaru-next`, using
`$HOME/.local/share/akaru-next` when `XDG_DATA_HOME` is unset, empty or relative. The producer
can publish the finished JSON file by renaming it into place in that directory.

Call `AppScope::open_with_bridge(database_path, secrets, data_directory)` on startup.
`akaru_core::linux_data_directory()` resolves the directory. Core imports before initializing
the default profile or opening a profile session. A missing file produces no import report.
After a successful commit, core archives the original under a unique
`bridge-archive/satra2-bridge-*.json` name and removes the launch file. Archive errors are
returned alongside the committed report and leave the launch file available for retry.
Malformed or conflicting bundles stay in place with their transaction rolled back.
