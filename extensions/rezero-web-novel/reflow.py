import re
import subprocess
import xml.etree.ElementTree as ET
from collections import Counter
from difflib import SequenceMatcher
from html import escape


SCENE = re.compile(r"(?:[*※×◆◇⁂✦=•]\s*){3,}|[-—]{4,}")
FOOTER = re.compile(
    r"(?m)^(?:Reading options\s+Text\s+Avoid spoilers|Comment\s+Reblog\s+Subscribe"
    r"|Tagged\s+Re: Zero|We\s+now\s+also\s+accept\s+USDT)\b"
)
COMMENTS = re.compile(r'(?m)^\d+ thoughts on "[^"]*?\(Part (\d+/\d+)\) "')
SPEAKER = r'[A-Z?][\w?]*(?: & [A-Z]\w+)?:\s*["“\[]'
DIALOGUE = re.compile(rf' (?:/ )?(?={SPEAKER})|(?<=\]) (?=[A-Z])|(?<=[.!?]") (?=[A-Z])')
HEADING = re.compile(
    r"^(?:CHAPTER \d+[AB]?|FINAL CHAPTER|INTERMISSION|INTERLUDE|SIDE STORY|APPENDIX):"
)
START, END = "\x01", "\x02"


def plain(text):
    return text.replace(START, "").replace(END, "")


def italic_page(raw, page):
    chars = []
    styles = []
    for line in page.findall("text"):
        for node in line.iter():
            if node.text:
                text = "".join(node.text.split())
                chars.append(text)
                styles.extend([node.tag == "i"] * len(text))
            if node.tail:
                text = "".join(node.tail.split())
                chars.append(text)
                styles.extend([False] * len(text))
    source = "".join(chars)
    target = "".join(raw.split())
    if source != target:
        matcher = SequenceMatcher(None, source, target, autojunk=False)
        if matcher.ratio() < 0.98:
            return raw
        aligned = [False] * len(target)
        for i, j, size in matcher.get_matching_blocks():
            aligned[j:j + size] = styles[i:i + size]
        styles = aligned

    output = []
    italic = False
    flags = iter(styles)
    for char in raw:
        style = False if char.isspace() else next(flags)
        if italic != style:
            output.append(START if style else END)
            italic = style
        output.append(char)
    if italic:
        output.append(END)
    return "".join(output).replace(END + " " + START, " ")


def extract(pdf):
    raw = subprocess.check_output(["pdftotext", "-layout", "-", "-"], input=pdf)
    pages = raw.decode("utf-8").rstrip("\f").split("\f")
    if b"Italic" in pdf or b"Oblique" in pdf:
        xml = subprocess.check_output(["pdftohtml", "-xml", "-i", "-stdout", "-", "-"], input=pdf)
        for page in ET.fromstring(xml).findall("page"):
            if page.find(".//i") is not None:
                index = int(page.get("number")) - 1
                pages[index] = italic_page(pages[index], page)
    return pages


def clean_pages(pages):
    lines = [p.strip("\n").split("\n") for p in pages if p.strip()]
    headers = Counter(p[0].strip() for p in lines)
    numbered = sum(p[-1].strip().isdigit() for p in lines) > len(lines) / 2
    for page in lines:
        top = page[0].strip()
        if len(lines) > 1 and headers[top] > len(lines) / 2 and not SCENE.fullmatch(top):
            page.pop(0)
        if page and page[-1].strip().isdigit() and (numbered or page[-1].startswith("    ")):
            page.pop()
        if content := "\n".join(page).strip():
            yield content


def continuation(previous, line):
    if re.match(SPEAKER, line):
        return False
    return not re.search(r'[.!?…\]”"。:—]$|--,?$', previous) or line[:1].islower()


def wrapped_blocks(pages):
    paragraph = ""
    for page in pages:
        page = re.sub(r"(?<!\S)\*(?:\s*\*){7,}(?!\S)", "\n***\n", page)
        for i, line in enumerate(page.split("\n")):
            line = " ".join(line.split())
            text = plain(line)
            boundary = not i and not continuation(plain(paragraph), text)
            special = SCENE.fullmatch(text) or HEADING.match(text) or text.isdigit()
            if paragraph and (not line or boundary or special):
                yield paragraph
                paragraph = ""
            if special:
                yield line
            elif line:
                space = "" if not paragraph or re.search(r"\w-$", plain(paragraph)) else " "
                paragraph += space + line
    if paragraph:
        yield paragraph


def paragraphs(pages):
    for block in wrapped_blocks(pages):
        if " is recruiting!" in block and "translators" in block:
            continue
        if "Patreon" in block and "support" in block.lower():
            continue
        dialogue = (len(block) >= 1000 or "] / " in block) and re.search(SPEAKER, block)
        run_on = len(block) > 2500 and not block.startswith(("“", "["))
        if START in block or not (dialogue or run_on):
            yield block
            continue
        for part in DIALOGUE.split(block):
            if len(part) <= 1200:
                yield part
                continue
            start = 0
            for gap in re.finditer(r"(?<=[.!?]) (?=[A-Z])", part):
                if gap.start() - start >= 350:
                    yield part[start:gap.start()]
                    start = gap.end()
            yield part[start:]


def chapter_html(title, body):
    blocks = [f"<h1>{escape(title, quote=False)}</h1>"]
    for part in body:
        if SCENE.fullmatch(plain(part)):
            if len(blocks) > 1 and blocks[-1] != "<hr>":
                blocks.append("<hr>")
        else:
            text = escape(part, quote=False).replace(START, "<em>").replace(END, "</em>")
            blocks.append(f"<p>{text}</p>")
    if blocks[-1] == "<hr>":
        blocks.pop()
    return "\n".join(blocks) + "\n"


def collection(pages):
    intro = []
    contents = {}
    title = None
    body = []
    for page in pages:
        lines = page.split("\n")
        if "CHAPTER LIST" in page[:120]:
            for line in lines:
                entry = re.sub(r"\s+\d+$", "", line.strip())
                contents[entry.upper()] = entry
            continue
        if HEADING.match(lines[0]):
            if title:
                yield title, intro + list(paragraphs(body))
                intro = []
            else:
                intro = list(paragraphs(body)) + ["***"]
            body = []
            heading = lines.pop(0)
            while lines and re.fullmatch(r"[A-Z,; ']+", lines[0].strip()):
                heading += " " + lines.pop(0).strip()
            title = contents.get(heading, heading.title())
            page = "\n".join(lines).strip()
        body.append(page)
    if not title:
        raise ValueError("No chapter headings in collection")
    yield title, intro + list(paragraphs(body))


def sections(title, parts, boundaries, front):
    for i, stop in zip(boundaries, boundaries[1:] + [len(parts)]):
        yield title + " · " + parts[i], front + parts[i + 1:stop]
        front = []


def anthology(title, parts):
    start = parts.index("Contents:") + 1
    end = next(i for i in range(start, len(parts)) if SCENE.fullmatch(parts[i]))
    stories = parts[start:end]
    front = parts[:start - 1]
    boundaries = []
    for i in range(end + 1, len(parts)):
        heading = re.sub(r"\[\d+\]$", "", parts[i])
        if heading in stories or (
            parts[i - 1].lower().strip("<> ") == "the end"
            and any(p.startswith("Original Translation by") for p in parts[i + 1:i + 4])
        ):
            boundaries.append(i)
    if len(boundaries) < len(stories):
        raise ValueError(f"Incomplete table of contents in {title}")
    yield from sections(title, parts, boundaries, front)


def chapters(path, pages):
    pages = list(clean_pages(pages))
    if re.match(r"a[34]-", path.name):
        yield from collection(pages)
        return

    text = FOOTER.split("\f".join(pages), maxsplit=1)[0].strip()
    if source_line := re.search(r"\n\x01?Source:", text[:250]):
        heading, source = text[:source_line.start()], text[source_line.end():]
        title = plain(heading).strip()
        text = source.strip().split("\n\n", 1)[1]
    elif text.startswith("Arc "):
        heading, text = text.split("\n\n", 1)
        title = heading.split(" - ", 2)[-1]
    else:
        title, text = text.split("\n", 1)

    title = " ".join(plain(title).split())
    if comments := COMMENTS.search(text):
        title = re.sub(r" \([^)]*\)$", "", title) + " · Part " + comments[1]
        text = re.split(r"(?m)^Next\s+Part\b", text[:comments.start()], maxsplit=1)[0]
        text = re.sub(r"(?m)^Previous\s+Chapter:\s*https?://[^\n]+(?:\n[^\n]+)*\n", "", text)
        text = re.sub(r"(?m)^(\*{3}[^\n]+\*{3})\n(?:\n\1\n)+", r"\1\n", text)
    body = list(paragraphs(text.strip().split("\f")))
    if body and plain(body[0]) == title:
        body.pop(0)
    if path.parent.name == "Tanpenshuu":
        yield from anthology(title, body)
    elif "Prologue" in body and "Epilogue" in body:
        boundaries = [i for i, p in enumerate(body) if re.fullmatch(r"Prologue|Chapter \d+|Epilogue", p)]
        yield from sections(title, body, boundaries, body[:boundaries[0]])
    else:
        yield title, body
