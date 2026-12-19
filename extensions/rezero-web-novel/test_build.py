import io
import json
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

from build import SOURCE, build
from metadata import arc_titles, bundle, download
from reflow import anthology, chapter_html, chapters, clean_pages, italic_page, paragraphs


class ReflowTests(unittest.TestCase):
    def test_running_header_and_page_numbers(self):
        pages = ["   The Observatory\n\nMoonlight hit\n\n1\n", "The Observatory\nthe glass.\n\n2\n"]
        blocks = list(paragraphs(clean_pages(pages)))

        self.assertEqual(blocks, ["Moonlight hit the glass."])

    def test_wraps_scenes_and_escaping(self):
        pages = ["Wind & rain\nfilled the sky.\n\n* * *\n\nA < B.\n\n※ ※ ※\nLights out."]
        result = chapter_html("A & B", paragraphs(pages))

        self.assertEqual(result, (
            "<h1>A &amp; B</h1>\n<p>Wind &amp; rain filled the sky.</p>\n"
            "<hr>\n<p>A &lt; B.</p>\n<hr>\n<p>Lights out.</p>\n"
        ))

    def test_inline_scene_in_collapsed_prose(self):
        body = paragraphs(["She waved. * * * * * * * * They sailed."])
        result = chapter_html("Departure", body)

        self.assertIn("<p>She waved.</p>\n<hr>\n<p>They sailed.</p>", result)

    def test_speech_and_scene_numbers_survive_page_breaks(self):
        pages = ["The bell rang.\n\n2", 'A: [Time to go.] / B: [Wait!]']
        blocks = list(paragraphs(clean_pages(pages)))

        self.assertEqual(blocks, ["The bell rang.", "2", "A: [Time to go.]", "B: [Wait!]"])

    def test_font_alignment_is_required_for_emphasis(self):
        style = ET.fromstring("<page><text>Look <i>up here</i>.</text></page>")
        page = italic_page("Look up here.", style)

        self.assertIn("<p>Look <em>up here</em>.</p>", chapter_html("Sky", [page]))
        self.assertEqual(italic_page("Stay here.", style), "Stay here.")

    def test_duplicate_glyphs_in_font_stream_do_not_duplicate_text(self):
        intro = "The road along the shore was empty. " * 4
        style = ET.fromstring(f"<page><text>{intro}GoGo <i>now</i>.</text></page>")
        page = italic_page(intro + "Go now.", style)

        self.assertIn("Go <em>now</em>.", chapter_html("Sky", [page]))
        self.assertNotIn("GoGo", page)

    def test_joined_dialogue_is_split_without_losing_words(self):
        text = "A quiet early morning. " * 60 + 'A: "Ready?" B: "Yes."'
        parts = list(paragraphs([text]))

        self.assertEqual(parts[-2:], ['A: "Ready?"', 'B: "Yes."'])
        self.assertEqual(" ".join(parts), text)

    def test_collection_removes_contents_but_keeps_preface_and_interludes(self):
        pages = [
            "Foreword",
            "CHAPTER LIST\nChapter 1: Arrival   3",
            "CHAPTER 1: ARRIVAL\nA ship approaches.",
            "INTERMISSION: NIGHT\nLight the lantern.",
        ]
        items = list(chapters(Path("a4-ph01.pdf"), pages))

        self.assertEqual(items, [
            ("Chapter 1: Arrival", ["Foreword", "***", "A ship approaches."]),
            ("Intermission: Night", ["Light the lantern."]),
        ])

    def test_anthology_includes_unlisted_bonus_story(self):
        parts = [
            "Credits", "Contents:", "Tide", "Mist", "***",
            "Tide", "One.", "Mist[3]", "Two.", ">>The End<<", "Fog",
            "Original Translation by Anonymous", "Three.",
        ]
        stories = list(anthology("Volume", parts))

        self.assertEqual(len(stories), 3)
        self.assertEqual(stories[0], ("Volume · Tide", ["Credits", "One."]))
        self.assertEqual(stories[-1][0], "Volume · Fog")

    def test_partial_post_excludes_links_and_comments(self):
        page = (
            'Arc 1 - Test - Chapter 1: Morning\n\nA gull cries.\n\nNext Part: link\n\n'
            '3 thoughts on " Morning (Part 1/2) "\nComment'
        )
        items = list(chapters(Path("001.pdf"), [page]))

        self.assertEqual(items, [("Chapter 1: Morning · Part 1/2", ["A gull cries."])])


class PackageTests(unittest.TestCase):
    def test_metadata_inherits_arc_art_in_reading_order(self):
        groups = json.loads((SOURCE / "groups.json").read_text())
        group_ids = {g["id"] for g in groups}
        categories = json.loads((SOURCE / "categories.json").read_text())
        by_id = {c["id"]: c for c in categories}
        arcs = [c["id"] for c in categories if "parent" not in c]

        self.assertEqual([g["id"] for g in groups], ["main", "if", "side", "tanpenshuu", "extras"])
        self.assertEqual(len(by_id), len(categories))
        self.assertEqual(arcs[:10], [f"arc-{n}" for n in range(1, 11)])
        for i, category in enumerate(categories, 1):
            self.assertEqual(category["order"], i)
            if "parent" not in category:
                self.assertIn(category["group"], group_ids)
                self.assertIn(category["anilistId"], (85737, 87262, 97369))
                self.assertTrue(category["description"])
                if category["id"].startswith("arc-"):
                    self.assertIn("CC BY-SA", category["description"])
                    for field in ("cover", "banner"):
                        self.assertTrue(category[field].startswith("https://re-zero.com/"))
            if "parent" in category:
                parent = by_id[category["parent"]]
                self.assertLess(parent["order"], i)
                self.assertNotIn("group", category)
                self.assertNotIn("anilistId", category)
                if not category["id"].startswith("tanpenshuu-"):
                    for field in ("cover", "banner"):
                        self.assertNotIn(field, category)

    def test_wiki_titles_and_image_validation_use_public_requests_only(self):
        pages = {
            "1": {"title": "Arc 2", "revisions": [{"*": "[[File:Harbour.png]]\n'''The Ferry''' at dawn"}]},
            "2": {"title": "Arc 1", "revisions": [{"*": "No heading"}]},
        }
        response = json.dumps({"query": {"pages": pages}}).encode()
        with patch("metadata.urlopen", return_value=io.BytesIO(response)) as fetch:
            self.assertEqual(arc_titles(), {"arc-2": "Arc 2 · The Ferry"})
        request = fetch.call_args.args[0]

        self.assertEqual(request.get_header("User-agent"), "Akaru/1.1.0")
        self.assertEqual(request.host, "rezero.fandom.com")
        self.assertIsNone(request.data)

        with patch("metadata.urlopen", return_value=io.BytesIO(b"<html>Unavailable</html>")):
            with self.assertRaises(ValueError):
                download("https://example.org/banner.png")

    def test_artwork_is_bundled_and_unavailable_metadata_keeps_its_fallback(self):
        arc = dict(id="arc-1", title="First", cover="https://example.org/a.jpg",
                   banner="https://example.org/b.png")
        with tempfile.TemporaryDirectory() as directory:
            with patch("metadata.arc_titles", return_value={"arc-1": "New title"}), patch(
                "metadata.download", side_effect=[b"image", TimeoutError()]
            ), patch("metadata.sys.stderr"):
                bundle(Path(directory), [arc])

            self.assertEqual(arc["title"], "New title")
            self.assertEqual(arc["cover"], "asset:art/arc-1-cover.jpg")
            self.assertEqual((Path(directory) / "art/arc-1-cover.jpg").read_bytes(), b"image")
            self.assertEqual(arc["banner"], "https://example.org/b.png")

    def test_zip_content_deduplication_and_numeric_order(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / "archive"
            output = Path(directory) / "output"
            arc = archive / "Arc_5_Test" / "Phase_1"
            arc.mkdir(parents=True)
            (arc / "10_late.pdf").write_bytes(b"Late\n\nAfter.")
            with ZipFile(archive / "bundle.zip", "w") as bundle:
                bundle.writestr("Arc_5_Test/Phase_1/1_copy.pdf", b"Late\n\nAfter.")
                bundle.writestr("Arc_5_Test/Phase_1/2_first.pdf", b"First\n\nBefore.")
                bundle.writestr("WCT_Side_Content/Arc_5/1_side.pdf", b"Extra\n\nBeside.")
                bundle.writestr("Extras_and_IFs/IF_Stories/Re_Kasaneru_IF_Greed.pdf", b"Greed\n\nContract.")
                bundle.writestr("WCT_Side_Content/EX_Volumes/020_Ex.pdf", b"Scarlet\n\nEmpire.")

            with patch("build.extract", side_effect=lambda pdf: [pdf.decode()]):
                build(archive, output, offline=True)
            entries = json.loads((output / "assets/chapters.json").read_text())
            novel = json.loads((output / "assets/novel.json").read_text())

            self.assertEqual([x["title"] for x in entries], ["First", "Late", "Extra", "Greed", "Scarlet"])
            self.assertEqual([x["number"] for x in entries], [1, 2, 3, 4, 5])
            self.assertEqual(entries[2]["category"], "arc-5-side")
            self.assertEqual(entries[3]["category"], "if-greed")
            self.assertEqual(entries[4]["category"], "ex-priscilla")
            self.assertEqual(len(novel["groups"]), 5)
            for entry in entries:
                self.assertTrue((output / "assets/chapters" / (entry["id"] + ".html")).exists())


if __name__ == "__main__":
    unittest.main()
