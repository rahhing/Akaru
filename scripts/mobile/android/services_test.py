import json
import os
import struct
import urllib.request
import zlib
from pathlib import Path

from device import APP
from stage_test import EPISODES, LATER_EPISODE, StageTest

ANIME = "Fixture Anime"
RELATED = "Lanterns at Low Tide"
HERO = "Isa Holm"
POPULAR = ("Night Shift at Pier Four", "The Salt Road")
OWN = "Akaru’s folder"
COLORS = [
    (232, 65, 60), (60, 179, 90), (50, 110, 220), (240, 200, 60),
    (150, 80, 200), (240, 140, 50), (60, 180, 180), (240, 110, 160),
]


def picture(color, width=600, height=900):
    row = b"\0" + bytes(color) * width

    def part(name, content):
        body = name + content

        return struct.pack(">I", len(content)) + body + struct.pack(">I", zlib.crc32(body))

    return (
        b"\x89PNG\r\n\x1a\n"
        + part(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + part(b"IDAT", zlib.compress(row * height))
        + part(b"IEND", b"")
    )


class TrackTest(StageTest):
    @property
    def changes(self):
        names = ("SaveMediaListEntry", "UpdateMediaListEntryProgress")

        return [
            question["body"]["variables"]
            for question in self.told("anilist", "/")
            if question["body"].get("operationName") in names
        ]

    def test_a_list_entry_is_edited(self):
        self.begin()
        self.connect_anilist()
        self.go_to("My lists")
        self.until("the entry", lambda: self.shown(ANIME))
        self.rest(1)
        self.keep("my lists of anilist")
        self.hold(ANIME)
        self.press("List options…")
        self.press("Edit list entry")
        self.wait("Finish date")
        self.rest(0.8)
        self.keep("list editor of anilist")
        self.write("2026-12-24", "Finish date")
        self.uncover("Save changes")
        self.press("Save changes")
        self.until("the change on AniList", lambda: self.changes)
        self.wait_until_gone("Save changes")
        self.rest(0.6)
        self.keep("list after the change")

        change = self.changes[0]

        self.assertEqual(change["mediaId"], 1)
        self.assertEqual(change["completedAt"]["day"], 24)
        self.check_understood("anilist", "strangers")

    def test_watching_reaches_every_tracker(self):
        self.wishes = ("--every-tracker",)
        self.begin("Jellyfin")
        self.connect_anilist()
        self.keep("every account")

        for tracker in ("MyAnimeList", "Trakt", "Simkl", "MDBList"):
            self.reach(tracker)

        self.open_series()
        self.play(0)
        self.seek(0.8)
        self.until("the next episode", lambda: self.shown("Play now"), 40)
        self.press("Play now")
        self.wait_for_next(1)
        self.leave_film()
        self.until("the change on AniList", lambda: self.changes, 30)

        for host in ("api.trakt.tv", "api.simkl.com", "api.mdblist.com"):
            self.until(
                f"a change on {host}",
                lambda: any(
                    question["host"] == host and question["method"] != "GET"
                    for question in self.heard("trackers")
                ),
                30,
            )

        self.assertEqual(self.changes[0]["mediaId"], 1)
        self.assertEqual(self.changes[0]["progress"], 1)
        self.check_understood("anilist", "trackers", "numbers", "jellyfin", "strangers")


class StreamTest(StageTest):
    def setUp(self):
        super().setUp()

        with urllib.request.urlopen(f"{self.stage}/swarm.example/announce", timeout=20) as answer:
            port = int.from_bytes(answer.read()[-3:-1])

        self.device.adb("reverse", f"tcp:{port}", f"tcp:{port}")

    def has_sources(self):
        return any(thing.name.startswith("Choose source, ") for thing in self.things)

    def open_sources(self):
        self.press(self.starting("Choose source, "))
        self.wait("Close sources")
        self.rest(1)

    def choose(self, tab, button):
        self.open_sources()
        self.press(tab)
        self.until(f"a source under {tab}", lambda: self.shown(button), 30)
        self.rest(1)
        self.keep(f"sources {tab}")
        self.tap(*self.spot(self.topmost(button)))
        self.wait_for_film(0.02)
        self.see_film()
        self.keep(f"film {tab}")
        self.press_control("Back")
        self.until("the title page", lambda: not self.shown("Seek") and self.has_sources())
        self.rest(1)

    def test_an_episode_plays_from_every_source(self):
        self.begin()
        self.install("Harbour Streams", "streams")
        self.install("Harbour Releases", "releases")
        self.connect_anilist()
        self.go_to("Settings")
        self.press("Media sources")
        self.reach("Real-Debrid, Connect", across=0.7 if self.is_tablet else 0.5)
        self.press("Real-Debrid, Connect")
        self.write("made-up-key", "API key")
        self.press("Connect")
        self.wait_until_keyboard_leaves()
        self.until(
            "the debrid account",
            lambda: not self.field("API key") and not self.shown("Real-Debrid, Connect"),
        )
        self.rest(1)
        self.keep("media sources")
        self.go_to("My lists")
        self.press(ANIME)
        self.until("the title page", self.has_sources)
        self.rest(1)
        self.keep("title from anilist")
        self.choose("Online", "Play")
        self.choose("Torrent", "Play")
        self.choose("Debrid", "Add and play")
        self.check_understood("debrid", "market", "strangers")


class PlexTest(StageTest):
    def test_an_episode_plays_from_plex(self):
        self.begin("Plex")
        self.keep("home from plex")
        self.open_series()
        self.play(0)
        self.pause()
        self.press("Skip intro")
        self.until("the end of the opening", lambda: self.progress > 0.28)
        self.go_on()
        self.keep("film from plex")
        self.leave_film()

        def last():
            return next(
                (
                    question
                    for question in reversed(self.heard("plex"))
                    if question["path"] == "/:/timeline"
                    and question["query"].get("state") == "stopped"
                ),
                None,
            )

        report = self.until("the report of the end", last)

        self.assertEqual(report["query"]["ratingKey"], "30")
        self.assertGreater(int(report["query"]["time"]), 33_000)
        self.check_understood("plex", "strangers")


class BrowseTest(StageTest):
    def turn_the_seasons(self, server):
        self.tell_stage("season")
        self.begin(server)
        self.open_series()
        self.press(self.starting("Season 2"))
        self.wait(LATER_EPISODE)
        self.until("the end of the first season", lambda: not self.says(EPISODES[0]))
        self.rest(0.8)
        self.keep("second season")
        self.press(self.starting("Season 1"))
        self.wait(EPISODES[0])
        self.rest(0.8)
        self.keep("first season")
        self.check_understood(server.lower(), "strangers")

    def test_the_seasons_of_jellyfin_answer(self):
        self.turn_the_seasons("Jellyfin")

    def test_the_seasons_of_plex_answer(self):
        self.turn_the_seasons("Plex")

    def test_a_followed_title_leads_to_its_relatives(self):
        self.begin()
        self.connect_anilist()
        self.go_to("Schedule")
        self.wait(ANIME)
        self.tap(*self.spot(self.topmost("Popular")))
        self.until("the popular titles", self.lists_what_is_popular)
        self.rest(1)
        self.keep("schedule of popular titles")
        self.tap(*self.spot(self.topmost("Following")))
        self.until("only followed titles", lambda: not self.says(RELATED))
        self.rest(1)
        self.keep("schedule of followed titles")
        self.press(self.until("the followed title", self.followed))
        self.wait("Related")
        self.rest(1)
        self.press("Related")
        self.wait(RELATED)
        self.rest(1)
        self.keep("related titles")
        self.press("Characters")
        self.wait(HERO)
        self.rest(1)
        self.keep("characters")
        self.check_understood("anilist", "dubs", "popular", "strangers")

    def lists_what_is_popular(self):
        names = [thing.name for thing in self.things]

        return all(any(title in name for name in names) for title in POPULAR)

    def followed(self):
        return next(
            (thing.name for thing in self.things if ANIME in thing.name and thing.is_button), None
        )


class AskTest(StageTest):
    def test_a_season_is_requested(self):
        self.begin()
        self.go_to("Settings")
        self.press("Library and servers")
        self.reach("Requests, Manage", across=0.7 if self.is_tablet else 0.5)
        self.press("Requests, Manage")
        self.write("https://seerr.example", "Server address")
        self.press("Check")
        self.uncover("Email")
        self.write("viewer@example.invalid", "Email")
        self.uncover("Password")
        self.write("made-up", "Password")
        self.keep("seerr sign in")
        self.uncover("Connect")
        self.press("Connect")
        self.wait("Disconnect")
        self.rest(1)
        self.keep("seerr connected")
        self.go_to("Discover")
        self.press(self.starting("AniList"))
        self.press("Movies & TV")

        wish = self.starting("Northern Line")

        self.rest(1)
        self.keep("movies and tv")
        shelf = self.reach(wish, lambda thing: thing.is_button)
        self.tap(*shelf.frame.middle)
        self.wait("Seasons")
        self.rest(1)
        self.press("Season 2")
        self.until("the request button", lambda: self.shown("Request 1 season"))
        self.keep("seerr request")
        self.press("Request 1 season")
        self.until("the request on Seerr", lambda: self.told("seerr", "/api/v1/request"))
        self.rest(1)
        self.keep("seerr after the request")

        request = self.told("seerr", "/api/v1/request")[0]["body"]

        self.assertEqual(request["mediaId"], 1399)
        self.assertEqual(request["seasons"], [2])
        self.check_understood("seerr", "strangers")


class PairTest(StageTest):
    greeting = "The lamps are lit. Sit down."
    answer_to_it = "Pass the tea"

    @property
    def party(self):
        return json.loads(self.ask_stage("GET", "party"))

    def pair_with_a_computer(self):
        self.begin()
        self.go_to("Settings")
        self.press("Accounts and sharing")
        self.reach("Use Akaru Link", across=0.7 if self.is_tablet else 0.5)
        self.press("Use Akaru Link")
        self.rest(1.5)
        self.keep("link settings")
        self.go_to("Akaru Link")
        self.wait("Join an invite")
        self.rest(1)
        self.keep("link")

        invite = self.tell_stage("invite")

        self.open_link(invite["address"])
        self.until("the invite", lambda: self.field("Invite address"), 40)
        self.rest(1)
        self.write(invite["code"], "Pairing code")
        self.press("Continue")
        self.wait("Confirm device", 30)
        self.wait_until_keyboard_leaves()
        self.rest(0.8)
        self.keep("link confirm")
        self.press("Confirm device")
        self.until("the shared library", lambda: self.shown("Library"), 30)
        self.rest(1)
        self.keep("link paired")

    def offers(self, name):
        self.show_controls()

        return bool(self.shown(name))

    def stands_where_the_computer_is(self):
        self.show_controls()

        return abs(self.progress - self.party["place"]) < 0.04

    def leave_the_player(self):
        self.press_control("Back")
        self.until(
            "the page before", lambda: not self.shown("Seek") and not self.says("Pause")
        )

    def test_a_paired_computer_shares_its_library(self):
        self.pair_with_a_computer()
        self.press("Library")
        self.wait("Harbour Lights - 01.mkv", 30)
        self.rest(1)
        self.keep("link library")
        self.press(
            "Play Harbour Lights - 01.mkv"
            if self.shown("Play Harbour Lights - 01.mkv")
            else "Play"
        )
        self.wait_for_film(0.02)
        self.rest(0.6)
        self.keep("link film")
        self.leave_the_player()
        self.check_understood("strangers")

    def test_a_party_of_a_computer_is_joined(self):
        self.pair_with_a_computer()
        self.tell_stage("party/begin")
        self.press("Watch parties" if self.shown("Watch parties") else "Parties")
        self.find("Join")
        self.rest(0.6)
        self.keep("party offered")
        self.press("Join")
        self.wait(self.greeting, 40)
        self.write(self.answer_to_it, "Write a message")
        self.press("Send")
        self.until(
            "the answer at the computer",
            lambda: self.answer_to_it in [said["text"] for said in self.party["chat"]],
        )
        self.rest(1)
        self.keep("party chat")
        self.assertEqual(self.party["people"], 2)

        self.press("Hide chat")
        self.wait_until_gone(self.greeting)
        self.wait_until_keyboard_leaves()
        self.until("the place of the computer", self.stands_where_the_computer_is)
        self.tell_stage("party/hold")
        self.until("the pause of the computer", lambda: self.offers("Play"))
        self.keep("party paused by the computer")
        self.assertTrue(self.stands_where_the_computer_is())
        self.tell_stage("party/go-on")
        self.until("the film to go on", lambda: self.offers("Pause"))
        self.keep("party goes on")
        self.leave_the_player()
        self.until("the computer alone", lambda: self.party["people"] == 1, 20)
        self.check_understood("strangers")


class NovelTest(StageTest):
    parts = [
        ("The Storm Gate", "Tidal charts"),
        ("Side stories", "A night without oil"),
        ("Main story", "Across the bay"),
    ]

    def test_a_web_novel_is_read_from_a_new_extension(self):
        self.begin()
        self.install("Lantern Library", "lantern")
        self.go_to("Novels")
        self.press("Web novels")
        self.rest(1.5)
        self.keep("web novels")
        self.press("Details")
        self.until(
            "the edition",
            lambda: self.says("Lantern Library") and (self.is_laid or self.shown("Read")),
        )
        self.rest(1)
        self.keep("web novel")
        if self.is_laid:
            self.press("The Midnight Atlas", lambda thing: thing.is_button)
        else:
            self.press("Read")
        self.wait("Start reading")
        self.rest(1)
        self.keep("web novel chapters")

        for part, chapter in self.parts:
            self.press(part)
            self.rest(0.6)
            self.reach(chapter)
            self.keep(f"web novel {part}")

        self.press("Across the bay")
        self.wait("The harbour lights went out one after the other.")
        self.rest(1)
        self.keep("web novel reader")
        self.check_understood("market", "novels", "strangers")


class OwnTest(StageTest):
    folder = "Harbour Lights"
    film = "Harbour Lights - 01.mkv"
    manga = "Paper Boats"

    def test_a_film_of_its_own_folder_plays(self):
        clip = Path(os.environ["AKARU_PROPS"]) / "clip-120.mkv"

        self.begin()
        self.connect_anilist()
        self.share(f"{self.folder}/{self.film}", clip.read_bytes())
        self.go_to("Home")
        self.go_to("Match inbox")
        self.wait(self.film, 30)
        self.rest(1)
        self.keep("match inbox with a film")
        self.assertTrue(self.says(f"{OWN}/{self.folder}"))
        self.press("Library folders")
        self.wait("Scan again")
        self.rest(0.8)
        self.keep("own folder")
        self.assertFalse(self.says("Remove"))
        self.press("Close")
        self.wait_until_gone("Scan again")
        self.name_the_film()
        self.go_to("Libraries")
        self.press("All titles")
        self.press(self.folder, lambda thing: thing.is_button)

        episode = self.starting("Play Episode 1")

        self.rest(1)
        self.reach(episode)
        self.press(episode)
        self.wait_for_film(0.02)
        self.rest(0.6)
        self.keep("own film")
        self.press_control("Back")
        self.until(
            "the title page again", lambda: not self.shown("Seek") and self.says("Details")
        )
        self.check_understood("anilist", "numbers", "strangers")

    def pull_the_strip(self, name):
        strip = self.field(name)

        if self.is_tablet or not strip:
            return
        self.drag((self.screen.width * 0.8, strip.frame.middle[1]), across=-200)
        self.rest(0.6)

    def name_the_film(self):
        name = "AniList or TMDB"

        if not self.is_tablet or self.is_laid:
            name = "AniList or TMDB number"
        self.press(self.film)
        self.wait("1 selected")
        self.rest(0.8)
        self.pull_the_strip(name)
        self.write("1", name)
        self.pull_the_strip(name)
        self.press("Use this number")
        self.wait("Apply")
        self.wait_until_keyboard_leaves()
        self.rest(0.8)
        self.keep("match change")
        self.press("Apply")
        self.wait("Nothing to review")

    def open_the_manga(self):
        def is_card(thing):
            return thing.is_button

        self.go_to("Manga")

        card = self.starting(self.manga)

        self.reach(card, is_card)
        self.press(card, is_card)
        self.wait("Reader settings")
        self.wait_until_gone("Loading page")
        self.rest(0.8)

    def test_an_own_manga_keeps_its_place(self):
        for place, color in enumerate(COLORS):
            self.share(f"{self.manga}/{place + 1}.png", picture(color))

        self.begin()
        self.go_to("Manga")
        self.wait("On this device")
        self.rest(1)
        self.keep("own manga")
        self.open_the_manga()

        first = self.look(self.page)

        self.drag(self.at(0.7, 0.5), across=-self.screen.width * 0.35)
        self.until(
            "the second page", lambda: self.difference(first, self.look(self.page)) > 10
        )
        self.wait_until_gone("Loading page")
        self.rest(1)

        second = self.look(self.page)

        self.keep("own manga second page")
        if not self.shown("Reader settings"):
            self.tap(*self.at(0.5, 0.5))
        self.press("Close the reader")
        self.wait("Continue reading")
        self.device.shell(f"am force-stop {APP}")
        self.start()
        self.until("the bar of Home", lambda: self.is_at("Home"), 40)
        self.rest(1)
        self.go_to("Manga")
        self.wait("Continue reading")
        self.open_the_manga()
        self.assertLess(self.difference(second, self.look(self.page)), 2, "another page is open")
        self.keep("own manga again")
