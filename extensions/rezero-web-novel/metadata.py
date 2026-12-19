import json
import re
import sys
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlencode
from urllib.request import Request, urlopen


def arc_titles():
    query = urlencode(dict(
        action="query", format="json", prop="revisions", rvprop="content", rvsection=0,
        titles="|".join(f"Arc {i}" for i in range(1, 11)),
    ))
    request = Request("https://rezero.fandom.com/api.php?" + query, headers={"User-Agent": "Akaru/1.1.0"})
    with urlopen(request, timeout=20) as response:
        pages = json.loads(response.read(1024 * 1024))["query"]["pages"]
    result = {}
    for page in pages.values():
        arc = page["title"]
        title = re.search(r"'{3}([\w ’,.-]{1,80})'{3}", page["revisions"][0]["*"])
        if title:
            result[arc.lower().replace(" ", "-")] = f"{arc} · {title[1]}"
    return result


def download(url):
    request = Request(url, headers={"User-Agent": "Akaru/1.1.0"})
    with urlopen(request, timeout=20) as response:
        data = response.read(12 * 1024 * 1024 + 1)
    if len(data) > 12 * 1024 * 1024 or not (
        data.startswith((b"\xff\xd8\xff", b"\x89PNG\r\n\x1a\n"))
        or (data.startswith(b"RIFF") and data[8:12] == b"WEBP")
    ):
        raise ValueError(f"Invalid artwork from {url}")
    return data


def bundle(assets, categories):
    try:
        titles = arc_titles()
    except (URLError, TimeoutError, ValueError, KeyError, IndexError, TypeError) as error:
        print(f"Keeping bundled arc titles: {error}", file=sys.stderr)
        titles = {}
    folder = assets / "art"
    folder.mkdir()
    for category in categories:
        category["title"] = titles.get(category["id"], category["title"])
        for field in ("cover", "banner"):
            url = category.get(field)
            if not url:
                continue
            path = folder / (category["id"] + "-" + field + Path(url).suffix)
            try:
                data = download(url)
            except (URLError, TimeoutError, ValueError) as error:
                print(f"Keeping artwork URL for {path.name}: {error}", file=sys.stderr)
                continue
            path.write_bytes(data)
            category[field] = "asset:art/" + path.name
