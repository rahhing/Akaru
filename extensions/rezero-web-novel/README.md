# Re:ZERO Web Novel

This local Akaru provider reads an English Re:ZERO collection you supply. The source tree contains the provider and original catalogue descriptions. Keep the PDFs, ZIPs and generated package private.

## Build

Use Python 3.10 or later and Poppler's `pdftotext` and `pdftohtml` on your PATH. From the project root, run

```sh
scripts/build-rezero-extension.sh "/path/to/archive" target/rezero-package
```

Choose a new or empty destination outside the archive. The archive root can contain loose `Arc_N_…` folders with optional `Phase_N` and `Interludes` folders, plus `Web_Novel_English.zip`, `Extras_and_IFs.zip` and `WCT_Side_Content.zip`. Preserve the directory names inside the ZIPs. The builder reads their entries in memory, compares SHA-256 digests and prefers loose files for identical copies. Different editions of a story remain separate.

The output directory is the installable unit. Keep `manifest.json`, `provider.js` and `assets/` together. The build needs no network access. The host can fetch artwork from AniList.

## Catalogue and reading order

The provider lists one novel. Searches for either the novel or a chapter return that novel. The chapter list follows the order in `categories.json` and the numeric prefixes within each group. Phase and arc-specific side stories reference their parent arc. Global chapter numbers are consecutive. Chapter IDs use the category, source filename and position within that PDF so adding a new arc does not renumber saved IDs.

The builder splits collections at chapter headings and short stories at their contents entries. Prefaces stay with the first chapter. It removes running headers, page numbers and web controls, preserves scene dividers, and retains emphasis where the font stream matches the text. When the source lacks paragraph breaks, dialogue and sentence boundaries guide reflow. Text extraction cannot recover absent illustrations, missing installments or characters already lost in the PDFs.

`assets/novel.json` holds author and category details. `assets/chapters.json` is the searchable index. Only `findChapterContent` reads a chapter file under `assets/chapters/`.

## Offline tests

The tests use synthetic documents and a JavaScript asset stub. Run them from the project root with Python and Node.js 20 or later.

```sh
python3 -B -m unittest discover -s extensions/rezero-web-novel
node --test extensions/rezero-web-novel/provider.test.js
```
