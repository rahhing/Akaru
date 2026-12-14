# Changelog

## Unreleased

- Added a native Arch package for Pacman. Kept a separate AppImage build path
  with a compatibility check for its declared Linux baseline.
- Bounded the desktop artwork cache and image decoding. The app can still
  show valid artwork if the cache cannot save it.
- Reduced detail in HTTP and extension diagnostics to avoid including
  authenticated URLs or request contents. Added limits to extension HTTP work
  and shared storage.
- Split settings navigation, Home layout, and appearance row definitions away
  from the controller. Moved reading and live TV review fixtures into their
  own modules.
- Added contributor guidance and an isolated headless Linux test runner.
- Fixed the Downloads free-space selector so it shows the actual reserve,
  including the default 64 MiB value, without rounding it to zero.
- Keep headings, cards, and controls below the spotlight content on Home and
  Libraries when the window is short.
- Use Plex episode completion for watched badges, preserve server seasons on
  matched title pages, and give watched episodes a gray treatment and a text
  label without disabling playback.
- Replace the full-height playback source drawer with a compact dialog.
- Size the title-page Download button to its label and padding.
- Update seek previews at the hovered timestamp, even while playback is paused,
  instead of reusing far-away frames.
- Keep episode stills in Continue Watching and use series art and metadata in the spotlight.
- Support dragging horizontal poster shelves when a hover card is open.
- Use one full-height hover panel for every poster and caption across the
  client. Clip it at the navigation and shelf edges without resizing it.
  Editable cards keep the separate Edit action in the lower-left footer.
  Do not render the original poster, badges, or caption under the hover card.
  Give the hover panel a small overhang without shifting neighboring tiles.


The [release checklist](docs/akaru-next/release-checklist.md) lists the checks
required before a build is published.
