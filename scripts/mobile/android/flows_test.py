import io
import zipfile

from finger_test import ON_ITS_SIDE, UPRIGHT
from stage_test import EPISODES, StageTest

BOOK = "The Island Beyond the Reef"
LINES = [
    "In the last hour before dawn the wind returned. It came in little breaths at first, just "
    "enough to stir the canvas.",
    "Beyond the headland the lanterns burned yellow through the mist. One by one the lights "
    "slipped out of view.",
    "The chart lay open on the deck. A thin blue line wound between the shoals and stopped just "
    "short of the reef.",
    "For a long while the only sound was the sea.",
]


def epub():
    paragraphs = "".join(f"<p>{line}</p>" for line in LINES)
    files = {
        "mimetype": "application/epub+zip",
        "META-INF/container.xml": '<container version="1.0" '
        'xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles>'
        '<rootfile full-path="package.opf" media-type="application/oebps-package+xml"/>'
        "</rootfiles></container>",
        "package.opf": '<package xmlns="http://www.idpf.org/2007/opf" version="3.0" '
        'unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">'
        f'<dc:identifier id="id">urn:akaru:made-up</dc:identifier><dc:title>{BOOK}</dc:title>'
        '<dc:language>en</dc:language></metadata><manifest><item id="chapter" '
        'href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest>'
        '<spine><itemref idref="chapter"/></spine></package>',
        "chapter.xhtml": '<html xmlns="http://www.w3.org/1999/xhtml"><head>'
        f"<title>{BOOK}</title></head><body><h2>The crossing</h2>{paragraphs}</body></html>",
    }
    archive = io.BytesIO()

    with zipfile.ZipFile(archive, "w", zipfile.ZIP_STORED) as book:
        for name, text in files.items():
            book.writestr(name, text)

    return archive.getvalue()


class BeginTest(StageTest):
    def test_the_app_is_set_up_with_a_server_and_remembers_it(self):
        self.begin("Jellyfin")
        self.keep("first home")
        self.show_places()
        self.wait(self.person)
        self.check_understood("jellyfin", "strangers")
        self.end_the_app()
        self.start()
        self.until("the bar of Home", lambda: self.is_at("Home"), 40)
        self.show_places()
        self.wait(self.person)

    def test_the_first_start_goes_on_without_animations(self):
        self.without_animations()
        self.begin("Jellyfin")
        self.keep("first home without animations")


class WatchTest(StageTest):
    def wait_for_the_report(self, service):
        def reports():
            return self.told(service, "/Sessions/Playing/Stopped")

        return self.until("the report of the end", reports)

    def track(self, start):
        return next((thing for thing in self.things if thing.name.startswith(start)), None)

    def choose_a_track(self, button, start):
        self.press_control(button, "Audio and subtitles")
        self.until("the tracks", lambda: self.track(start))
        self.rest(0.7)
        self.assertFalse(self.track(start).is_chosen, start)
        self.press(self.track(start).name)
        self.until(start, lambda: self.track(start).is_chosen)
        self.keep(f"film {button}")
        self.tap(*self.at(0.5, 0.2))
        self.until("the closed menu", lambda: not self.track(start))
        self.rest(0.4)

    def test_sound_and_subtitles_are_switched(self):
        self.begin("Jellyfin")
        self.open_series()
        self.play(0)
        self.see_film()
        self.choose_a_track("Subtitles", "Subtitles, German")
        self.choose_a_track("Audio", "Audio, Japanese")
        self.leave_film()

        def tells_the_choice(report):
            told = report["body"]

            return told.get("AudioStreamIndex") == 1 and told.get("SubtitleStreamIndex") == 4

        self.until(
            "the report of the chosen tracks",
            lambda: any(map(tells_the_choice, self.wait_for_the_report("jellyfin"))),
        )
        self.check_understood("jellyfin", "strangers")

    def test_an_episode_plays_from_a_server(self):
        self.begin("Jellyfin")
        self.open_series()
        self.keep("series")
        self.play(0)
        self.see_film()
        self.keep("film")
        self.pause()
        self.seek(0.6)
        self.until("the new place", lambda: abs(self.progress - 0.6) < 0.06)
        self.go_on()
        if not self.is_laid:
            self.turn(ON_ITS_SIDE)
            self.rest(1.2)
            self.show_controls()
            self.see_film()
            self.keep("film on its side")
            self.turn(UPRIGHT)
            self.rest(0.8)
        self.leave_the_app()
        self.rest(2)
        self.come_back()
        self.rest(1)
        self.show_controls()
        self.until("the film that went on in a small window", lambda: self.shown("Pause"))
        self.leave_film()
        self.wait_for_the_report("jellyfin")
        self.check_understood("jellyfin", "strangers")

    def test_an_episode_plays_from_emby(self):
        self.begin("Emby")
        self.open_series()
        self.play(0)
        self.see_film()
        self.keep("film from emby")
        self.pause()
        self.go_on()
        self.leave_film()

        reports = self.wait_for_the_report("emby")

        self.assertEqual({report["body"]["ItemId"] for report in reports}, {"episode-0"})
        self.check_understood("emby", "strangers")


class SpoilerTest(StageTest):
    def test_spoilers_stay_hidden(self):
        hidden = "Play Episode 2, spoilers hidden"

        def is_switch(thing):
            return thing.is_button

        self.begin("Jellyfin")
        self.go_to("Settings")
        self.press("Look and feel")
        self.reach("Hide spoilers", is_switch, across=0.7 if self.is_tablet else 0.5)
        self.press("Hide spoilers", is_switch)
        self.until(
            "the switch", lambda: any(thing.is_chosen for thing in self.shown("Hide spoilers"))
        )
        self.open_series(showing=hidden)

        card = self.reach(hidden).frame

        self.rest(0.6)
        self.keep("hidden spoilers")
        self.tell("hidden spoilers")
        self.assertTrue(self.says("Picture hidden"), "the picture is shown")
        for name in EPISODES:
            self.assertFalse(self.says(name), f"{name} is told")

        reveal = next(
            thing for thing in self.shown("Reveal") if card.holds(thing.frame.middle)
        )

        self.tap(*reveal.frame.middle)
        self.wait(EPISODES[1])
        self.rest(0.6)
        self.keep("one revealed episode")
        self.assertFalse(self.says(EPISODES[2]), "another episode is told")


class SaveTest(StageTest):
    def open_saved(self):
        card = self.find("Delete saved copy")

        if self.shown("Open"):
            self.press("Open")
        else:
            self.tap(self.screen.width * 0.4, card.frame.middle[1])

    def test_a_saved_episode_plays_without_the_server(self):
        self.begin("Jellyfin")
        self.open_series()
        self.tap(*self.reach("Download episode").frame.middle)
        self.allow_mobile_data()
        self.allow_notifications()
        self.leave_series()
        self.go_to("Downloads")
        self.press("Saved")
        self.until("the saved episode", lambda: self.says("Delete saved copy"), 60)
        self.rest(1)
        self.keep("saved")
        self.press("Offline mode")
        self.wait("Offline mode is on")
        self.tell_stage("close/jellyfin")
        self.tell_stage("forget")

        self.open_saved()
        self.until("the title page", lambda: self.shows(" watched"))
        self.rest(1)
        self.play(0)
        self.see_film()
        self.keep("film without the server")
        self.leave_film()
        self.assertEqual([question["path"] for question in self.heard("jellyfin")], [])


class ReadTest(StageTest):
    @property
    def saving_ring(self):
        return next(
            (
                thing
                for thing in self.things
                if thing.name.endswith("% · Open Downloads") and not thing.name.startswith("0%")
            ),
            None,
        )

    def open_the_chapters(self):
        self.begin()
        self.install("Harbour Manga", "manga")
        self.connect_anilist()
        self.go_to("Manga")
        self.press("Details")
        self.until("the chapters", lambda: self.shown("Download"))
        self.rest(1)
        self.keep("manga title")
        self.reach("Download")
        self.rest(0.6)

    def read_two_pages(self, row):
        self.tap(self.screen.width * 0.4, row)
        self.wait("Reader settings")
        self.rest(2)
        self.keep("manga page")

        first = self.look(self.page)

        self.tap(*self.at(0.5, 0.5))
        self.until("the page alone", lambda: not self.shown("Reader settings"))
        self.drag(self.at(0.4, 0.5), across=self.screen.width * 0.35)
        self.until(
            "the next page", lambda: self.difference(first, self.look(self.page)) > 2
        )
        self.rest(0.8)
        self.keep("manga second page")

    def test_a_manga_chapter_is_read(self):
        self.open_the_chapters()
        self.read_two_pages(self.find("Download").frame.middle[1])
        self.check_understood("market", "strangers")

    def test_a_saved_chapter_is_read_without_its_source(self):
        self.open_the_chapters()
        self.grant_notifications()
        self.tell_stage("slow/on")

        x, y = self.spot(self.topmost("Download"))

        self.tap(x, y)
        self.allow_mobile_data()
        self.until("the ring", lambda: self.saving_ring)
        self.keep("manga ring")
        self.until("the saved chapter", lambda: not self.saving_ring and self.says("aved"), 40)
        self.rest(1)
        self.keep("manga saved")
        self.tell_stage("close/pages")
        self.read_two_pages(y)


class ListenTest(StageTest):
    def open_the_book(self):
        self.share(f"{BOOK}.epub", epub())
        self.begin()
        self.go_to("Manga")
        self.press("Books")
        self.press(BOOK)
        self.wait("Reader settings")
        self.rest(1)
        self.keep("book")
        self.press("Read aloud")
        self.rest(0.8)

    def listen_from_the_second_line(self, patience=150):
        self.wait("Stop reading aloud", 60)

        second = self.until(
            "the second line",
            lambda: next((thing for thing in self.things if thing.says(LINES[1])), None),
        )

        last, moves = self.look(second.frame), 0

        self.tap(second.frame.x + 40, second.frame.y + 14)
        self.rest(0.5)
        if self.says("Play"):
            self.press("Play")

        def words_moved():
            nonlocal last, moves

            self.rest(0.3)

            now = self.look(second.frame)

            moves += self.difference(last, now) > 1
            last = now

            return moves >= 3 and self.shown("Pause")

        self.until("the marked words", words_moved, patience)
        self.keep("reading the tapped line")
        self.press("Stop reading aloud")
        self.wait_until_gone("Stop reading aloud")

    def test_the_device_speaks_from_the_tapped_line(self):
        self.open_the_book()
        self.until(
            "the device or a choice",
            lambda: self.says("Stop reading aloud") or self.says("Choose a model"),
        )
        if self.says("Choose a model"):
            self.skipTest("this device has no speech engine")
        self.keep("the device is ready")
        self.listen_from_the_second_line()

    def test_a_downloaded_voice_speaks_from_the_tapped_line(self):
        self.addCleanup(self.forget_the_wifi)
        self.join_the_wifi()
        self.open_the_book()
        self.until(
            "the device or a choice",
            lambda: self.says("Stop reading aloud") or self.says("Choose a model"),
        )
        if not self.says("Choose a model"):
            self.press("Read aloud settings")
            self.rest(0.8)
            self.press("Compare models")
            self.rest(0.8)
        self.press("Kokoro 82M")
        self.rest(0.5)
        self.keep("Kokoro")
        self.press("Download")
        self.until("the voice", lambda: self.says("Choose a voice"), 120)
        self.press("Heart, English · American · Female")
        self.rest(0.6)
        self.press("Start listening")
        self.listen_from_the_second_line(patience=180)


class GuardTest(StageTest):
    pin = "4271"

    def lock_the_profile(self):
        self.begin()
        self.show_places()
        self.press(self.person)
        self.press("Edit profile")
        self.write(self.pin, "Four digits")
        self.press("Set PIN")
        self.until("the lock", lambda: self.field("New PIN"))
        self.rest(0.8)
        self.keep("profile with a pin")
        self.uncover("Done")
        self.press("Done")
        self.wait_until_keyboard_leaves()
        self.wait_until_gone("PIN lock")

    def open_the_profile(self):
        self.write(self.pin, "Four digits")
        self.until("the bar of Home", lambda: self.is_at("Home"))
        self.wait_until_keyboard_leaves()

    def test_a_locked_profile_waits_when_akaru_starts_again(self):
        self.lock_the_profile()
        self.end_the_app()
        self.start()
        self.wait("Who’s watching?", 40)
        self.rest(0.8)
        self.keep("locked at the start")
        self.press(f"{self.person}, locked")
        self.open_the_profile()

    def test_a_pin_guards_a_profile(self):
        self.lock_the_profile()
        self.show_places()
        self.press(self.person)
        self.press("Switch profile")
        self.wait("Who’s watching?")
        self.rest(0.8)
        self.keep("a locked profile")
        self.press(f"{self.person}, locked")
        self.write("1111", "Four digits")
        self.wait("That PIN isn’t right. Try again.")
        self.rest(1)
        self.keep("a wrong pin")
        self.assertTrue(self.says("Who’s watching?"), "a wrong PIN opened the profile")
        self.open_the_profile()
        self.rest(1)
        self.keep("home after the pin")


class HearTest(StageTest):
    album = "Low Orbit"
    second = "The Last Frequency"

    def test_an_album_plays(self):
        self.begin("Jellyfin")
        self.go_to("Music")
        self.press("Albums")
        self.rest(1)
        self.keep("albums")
        self.press(self.starting(self.album))
        self.wait(self.second)
        self.rest(1)
        self.keep("album")
        self.press("Play")
        self.wait("Open now playing")
        self.press("Open now playing")
        self.wait("Close now playing")
        self.rest(1)
        self.keep("now playing")
        self.press("Lyrics")
        self.rest(1)
        self.keep("lyrics")
        self.press("Queue")
        self.rest(1)
        self.keep("queue")
        self.press("Pause")
        self.until("the pause", lambda: self.shown("Play"))
        self.press("Play")
        self.until("the song to go on", lambda: self.shown("Pause"))
        self.press("Next")
        self.wait(self.second)
        self.keep("second song")
        self.press("Close now playing")
        self.wait_until_gone("Close now playing")
        self.check_understood("jellyfin", "strangers")

    def test_a_channel_plays(self):
        self.begin("Jellyfin")
        self.go_to("Settings")
        self.press("Library and servers")
        self.reach("Show Live TV")
        self.press("Show Live TV")
        self.rest(0.8)
        self.keep("live tv switch")
        self.go_to("Live TV")
        self.wait("Island One")
        self.rest(1)
        self.keep("live tv")
        self.press(self.starting("Morning Ferry"))
        self.wait("Close")
        self.rest(0.8)
        self.keep("programme")
        self.press("Close")
        self.wait_until_gone("Close")
        self.press("Channels")
        self.press("Watch Island One")
        self.until("the channel", lambda: self.shown("Pause") or self.shown("Back"), 30)
        self.see_film()
        self.keep("channel")
        self.press_control("Back")
        self.wait("Channels")
        self.until(
            "the tuner to be given back",
            lambda: self.told("jellyfin", "/LiveStreams/Close"),
        )
        self.check_understood("jellyfin", "strangers")
