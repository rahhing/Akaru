# Re:ZERO Web Novel

This local Akaru provider reads an English Re:ZERO collection you supply. The source tree contains the provider and catalogue metadata. Keep the PDFs, ZIPs and generated package private.

## Build

Use Python 3.10 or later and Poppler's `pdftotext` and `pdftohtml` on your PATH. From the project root, run

```sh
scripts/build-rezero-extension.sh "/path/to/archive" target/rezero-package
```

Choose a new or empty destination outside the archive. The archive root can contain loose `Arc_N_…` folders with optional `Phase_N` and `Interludes` folders, plus `Web_Novel_English.zip`, `Extras_and_IFs.zip` and `WCT_Side_Content.zip`. Preserve the directory names inside the ZIPs. The builder reads their entries in memory, compares SHA-256 digests and prefers loose files for identical copies. Different editions of a story remain separate.

The output directory is the installable unit. Keep `manifest.json`, `provider.js` and `assets/` together. The builder refreshes the English arc titles in one MediaWiki request and downloads the Japanese covers and matching background illustrations into `assets/art/`. Only public metadata and artwork URLs are requested. Archive contents stay local. The installed provider reads package assets without network permissions. Pass `--offline` to skip requests. Unavailable titles retain the bundled wording and missing images retain their publisher URLs for the host to load when online.

## Metadata sources

The English arc titles and condensed synopses are adapted from the [Re:Zero Wiki](https://rezero.fandom.com/) contributors under [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/). The adaptations use the same licence. The descriptions are edited for length and spoilers, so builds keep the reviewed text. The linked arc pages list the light novel volumes.

| Arc | Light novel volumes |
| --- | --- |
| [1](https://rezero.fandom.com/wiki/Arc_1) | 1 |
| [2](https://rezero.fandom.com/wiki/Arc_2) | 2–3 |
| [3](https://rezero.fandom.com/wiki/Arc_3) | 4–9 |
| [4](https://rezero.fandom.com/wiki/Arc_4) | 10–15 |
| [5](https://rezero.fandom.com/wiki/Arc_5) | 16–20 |
| [6](https://rezero.fandom.com/wiki/Arc_6) | 21–25 |
| [7](https://rezero.fandom.com/wiki/Arc_7) | 26–33 |
| [8](https://rezero.fandom.com/wiki/Arc_8) | 34–38 |
| [9](https://rezero.fandom.com/wiki/Arc_9) | 39–43 |
| [10](https://rezero.fandom.com/wiki/Arc_10) | 44 onward |

Each arc uses the first volume’s [official cover](https://re-zero.com/books/) and [publisher background](https://re-zero.com/). Artwork belongs to its respective rights holders and is excluded from the text licence. The series uses [AniList’s light novel entry](https://anilist.co/manga/85737/) for its link and shelf artwork. Phases inherit their parent’s artwork, synopsis and AniList link.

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
