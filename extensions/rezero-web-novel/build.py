import argparse
import hashlib
import json
import re
import shutil
import tempfile
from collections import Counter
from pathlib import Path
from zipfile import ZipFile

from metadata import bundle
from reflow import chapter_html, chapters, extract


SOURCE = Path(__file__).resolve().parent


def documents(archive):
    for path in sorted(archive.rglob("*.pdf")):
        yield path.relative_to(archive), path.read_bytes()
    for path in sorted(archive.glob("*.zip")):
        with ZipFile(path) as zipped:
            for name in sorted(zipped.namelist()):
                if name.lower().endswith(".pdf"):
                    yield Path(name), zipped.read(name)


IF_ROUTES = {
    "Re_Butterfly_Dream_Lust_IF.pdf": "if-lust",
    "Re_Kasaneru_IF_Greed.pdf": "if-greed",
    "Re_Ayamatsu_IF_Pride.pdf": "if-pride",
    "Re_Oboreru_IF_Wrath.pdf": "if-wrath",
    "Re_Tsugihagu_IF_Gluttony.pdf": "if-gluttony",
    "Re_School_IF_Ch1_First_Period.pdf": "if-vainglory",
    "Re_Mimagau_IF_Ch1.pdf": "if-mimagau",
    "Re_Azamuku_IF_Vollachia.pdf": "if-azamuku",
    "Re_Azamuku_Supplement.pdf": "if-azamuku",
}

TANPENSHUU_VOLUMES = {
    "002_Tanpenshuu_Volume_1.pdf": "tanpenshuu-1",
    "003_Tanpenshuu_Volume_2.pdf": "tanpenshuu-2",
    "004_Tanpenshuu_Volume_3.pdf": "tanpenshuu-3",
}


def category(path):
    if "WCT_Side_Content" in path.parts:
        if path.parent.name.startswith("Arc_"):
            return "arc-" + path.parent.name[4:] + "-side"
        if path.parent.name == "Tanpenshuu":
            return TANPENSHUU_VOLUMES.get(path.name, "tanpenshuu")
        if path.parent.name == "Bluray_Novels_and_Databooks":
            return "bd-loving-days"
        if path.parent.name == "EX_Volumes":
            return "ex-priscilla"
        return "extras"
    if "Extras_and_IFs" in path.parts:
        if path.parent.name == "IF_Stories":
            return IF_ROUTES.get(path.name, "if-pride")
        return {
            "Rem_Sloth_IF": "sloth",
            "Side_Stories": "side",
            "Extra_Pages": "extras",
        }[path.parent.name]

    arc = next(p for p in path.parts if p.startswith("Arc_"))
    key = "arc-" + arc.split("_")[1]
    if path.parent.name.startswith("Phase_"):
        return key + "-phase-" + path.parent.name[6:]
    if path.parent.name == "Interludes":
        return key + "-interludes"
    return key


def stable_id_group(group):
    if group.startswith("if-"):
        return "if"
    if group.startswith("tanpenshuu-"):
        return "tanpenshuu"
    if group in ("bd-loving-days", "ex-priscilla"):
        return "extras"
    return group


def reading_order(path):
    if path.name.startswith("a4-ph"):
        return (0, 0, path.name)
    match = re.match(r"(\d+)_", path.name)
    if match:
        return (1, int(match.group(1)), path.name)
    return (2, 0, path.name)


def write_json(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False) + "\n", encoding="utf-8")


def build(archive, output, *, offline=False):
    groups = json.loads((SOURCE / "groups.json").read_text(encoding="utf-8"))
    categories = json.loads((SOURCE / "categories.json").read_text(encoding="utf-8"))
    order = {c["id"]: c["order"] for c in categories}
    folder = output / "assets" / "chapters"
    folder.mkdir(parents=True)
    if not offline:
        bundle(output / "assets", categories)
    seen = set()
    index = []
    author = ""
    duplicates = 0
    for path, pdf in documents(archive):
        digest = hashlib.sha256(pdf).digest()
        if digest in seen:
            duplicates += 1
            continue
        seen.add(digest)
        group = category(path)
        id_group = stable_id_group(group)
        pages = extract(pdf)
        if not author:
            credit = re.search(r"rights belong to ([^,\n]+),\s*the original author", pages[0], re.I)
            if credit:
                author = credit[1].strip().title()
        for part, (title, body) in enumerate(chapters(path, pages)):
            if not title or not body:
                raise ValueError(f"Missing title or content in {path}, part {part + 1}")
            key = f"{id_group}/{path.name}/{part}"
            identifier = hashlib.sha256(key.encode()).hexdigest()[:24]
            with (folder / f"{identifier}.html").open("x", encoding="utf-8") as file:
                file.write(chapter_html(title, body))
            entry = dict(id=identifier, title=title, category=group)
            index.append((order[group], reading_order(path), part, entry))

    if not index:
        raise ValueError("No chapter PDFs found")
    listing = [entry for *_, entry in sorted(index)]
    for number, chapter in enumerate(listing, 1):
        chapter["number"] = number
    write_json(output / "assets/chapters.json", listing)
    write_json(output / "assets/novel.json", dict(author=author, groups=groups, categories=categories))
    for filename in ["manifest.json", "provider.js"]:
        shutil.copyfile(SOURCE / filename, output / filename)
    print(f"{len(seen)} PDFs, {duplicates} duplicates, {len(listing)} chapters")
    for group, count in Counter(item["category"] for item in listing).items():
        print(group, count)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--offline", action="store_true", help="Keep remote artwork URLs")
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists() and (not output.is_dir() or any(output.iterdir())):
        parser.error("Choose a new or empty output directory")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        staging = Path(temp) / "package"
        build(args.archive, staging, offline=args.offline)
        staging.rename(output)


if __name__ == "__main__":
    main()
