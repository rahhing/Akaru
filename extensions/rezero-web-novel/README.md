# Re:ZERO Web Novel

This local Akaru provider reads an English Re:ZERO collection you supply. The source tree contains the provider and catalogue metadata. Keep the PDFs, ZIPs and generated package private.

## Build

Use Python 3.10 or later and Poppler's `pdftotext` and `pdftohtml` on your PATH. From the project root, run

```sh
scripts/build-rezero-extension.sh "/path/to/archive" target/rezero-package
```

Choose a new or empty destination outside the archive. The archive root can contain loose `Arc_N_…` folders with optional `Phase_N` and `Interludes` folders, plus `Web_Novel_English.zip`, `Extras_and_IFs.zip` and `WCT_Side_Content.zip`. Preserve the directory names inside the ZIPs. The builder reads their entries in memory, compares SHA-256 digests and prefers loose files for identical copies. Different editions of a story remain separate.

The output directory is the installable unit. Keep `manifest.json`, `provider.js` and `assets/` together. The builder refreshes the English arc titles in one MediaWiki request and downloads the Japanese covers and matching background illustrations into `assets/art/`. Only public metadata and artwork URLs are requested. Archive contents stay local. The installed provider reads package assets without network permissions. Pass `--offline` to skip requests. Unavailable titles retain the bundled wording and missing images retain their publisher or AniList URLs for the host to load when online.

## Metadata sources

The English titles and condensed synopses are adapted from the [Re:Zero Wiki](https://rezero.fandom.com/) contributors under [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/). The adaptations use the same licence. The descriptions are edited for length and spoilers, so builds keep the reviewed text.

`groups.json` sorts categories into five top-level pill groups: **Main story** (`main`), **IF stories** (`if`), **Side stories** (`side`), **Tanpenshuu** (`tanpenshuu`), and **Extras** (`extras`).

| Category | Source | Light novel / AniList |
| --- | --- | --- |
| [Arc 1](https://rezero.fandom.com/wiki/Arc_1) | Re:Zero Wiki | Vol. 1 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 2](https://rezero.fandom.com/wiki/Arc_2) | Re:Zero Wiki | Vols. 2–3 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 3](https://rezero.fandom.com/wiki/Arc_3) | Re:Zero Wiki | Vols. 4–9 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 4](https://rezero.fandom.com/wiki/Arc_4) | Re:Zero Wiki | Vols. 10–15 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 5](https://rezero.fandom.com/wiki/Arc_5) | Re:Zero Wiki | Vols. 16–20 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 6](https://rezero.fandom.com/wiki/Arc_6) | Re:Zero Wiki | Vols. 21–25 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 7](https://rezero.fandom.com/wiki/Arc_7) | Re:Zero Wiki | Vols. 26–33 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 8](https://rezero.fandom.com/wiki/Arc_8) | Re:Zero Wiki | Vols. 34–38 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 9](https://rezero.fandom.com/wiki/Arc_9) | Re:Zero Wiki | Vols. 39–43 · [AniList 85737](https://anilist.co/manga/85737/) |
| [Arc 10](https://rezero.fandom.com/wiki/Arc_10) | Re:Zero Wiki | Vols. 44+ · [AniList 85737](https://anilist.co/manga/85737/) |
| [IF routes](https://rezero.fandom.com/wiki/Re:Zero_EX) (`if-*`, `sloth`) | Re:Zero Wiki (`Re:Zero EX`, `Re:IF`, `Re:IF Kasaneru`, `Re:IF Ayamatsu`) | [AniList 85737](https://anilist.co/manga/85737/) |
| [Side stories](https://rezero.fandom.com/wiki/Re:Zero_Anecdotes) (`side`) | Re:Zero Wiki (`Re:Zero Anecdotes`, `Re:Zero EX`) & archive sources | [AniList 85737](https://anilist.co/manga/85737/) |
| [Tanpenshuu](https://rezero.fandom.com/wiki/Re:Zero_Tanpenshuu_Volume_1) (Vols. 1–3) | Re:Zero Wiki (`Re:Zero Tanpenshuu Volume 1`–`3`) | [AniList 97369](https://anilist.co/manga/97369/) |
| [Loving the Days Gone By](https://rezero.fandom.com/wiki/Re:Zero_Prequel:_Loving_the_Days_Gone_By) | Re:Zero Wiki (`Season 2 BD 5`) | [AniList 85737](https://anilist.co/manga/85737/) |
| [Ex 5 Side Story](https://rezero.fandom.com/wiki/Re:Zero_Ex_Light_Novel_Volume_5) | Re:Zero Wiki (`Re:Zero Ex Light Novel Volume 5`) | [AniList 87262](https://anilist.co/manga/87262/) |

Each arc, Tanpenshuu volume and Ex 5 entry uses its [official publisher cover](https://re-zero.com/books/) and [publisher background](https://re-zero.com/) where available. Artwork belongs to its respective rights holders and is excluded from the text licence. Phases and arc side stories inherit their parent’s artwork and AniList link.

## Catalogue and reading order

The provider lists one novel. Searches for either the novel or a chapter return that novel. `groups.json` and `categories.json` define the group pill bar, parent entries, and nested parts. Phase and arc-specific side stories reference their parent arc, Tanpenshuu volumes reference `tanpenshuu`, and IF stories are split per route under `if`. Global chapter numbers are consecutive. Chapter IDs hash the stable legacy category prefix, source filename and position within that PDF so reorganizing categories keeps saved reading positions intact.

The builder splits collections at chapter headings and short stories at their contents entries. Prefaces stay with the first chapter. It removes running headers, page numbers and web controls, preserves scene dividers, and retains emphasis where the font stream matches the text. When the source lacks paragraph breaks, dialogue and sentence boundaries guide reflow. Text extraction cannot recover absent illustrations, missing installments or characters already lost in the PDFs.

`assets/novel.json` holds author and category details. `assets/chapters.json` is the searchable index. Only `findChapterContent` reads a chapter file under `assets/chapters/`.

## Offline tests

The tests use synthetic documents and a JavaScript asset stub. Run them from the project root with Python and Node.js 20 or later.

```sh
python3 -B -m unittest discover -s extensions/rezero-web-novel
node --test extensions/rezero-web-novel/provider.test.js
```
