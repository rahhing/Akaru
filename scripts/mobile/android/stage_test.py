import json
import os
import re
import unittest
import urllib.request

from device import APP, Frame
from finger_test import FingerTest

EPISODES = ["Opening Signal", "Second Signal", "The Long Pier", "Low Water"]
LATER_EPISODE = "The Tide Returns"
ASKS_ABOUT_NOTIFICATIONS = 33
ALLOW, REFUSE = "Allow", "Don’t allow"
WIFI, INTERNET_CHECK = "AndroidWifi", "captive_portal_mode"
SHARED = f"/sdcard/Android/data/{APP}/files"
TOKEN = "stand-in.eyJleHAiOjQxMDI0NDQ4MDB9.signature"


def share_of(line):
    try:
        return float(line.value) / 100 if line else -1
    except ValueError:
        return -1


@unittest.skipUnless(os.environ.get("AKARU_STAGE"), "the made-up services are not there")
class StageTest(FingerTest):
    person = "Robin"
    user = "test-user"
    password = "test-password"
    series = "Harbour Lights"
    stage = os.environ.get("AKARU_STAGE", "")
    wishes = ()

    @property
    def arguments(self):
        return "--stage", self.stage, *self.wishes

    def setUp(self):
        super().setUp()
        self.tell_stage("again")

    def ask_stage(self, method, words):
        request = urllib.request.Request(f"{self.stage}/stage/{words}", method=method)

        with urllib.request.urlopen(request, timeout=20) as answer:
            return answer.read()

    def tell_stage(self, words):
        answer = self.ask_stage("POST", words)

        return json.loads(answer) if answer.strip() else None

    def heard(self, service):
        return json.loads(self.ask_stage("GET", f"heard/{service}"))

    def told(self, service, path):
        return [
            question
            for question in self.heard(service)
            if question["method"] != "GET" and question["path"] == path
        ]

    def check_understood(self, *services):
        for service in services:
            unknown = [
                f"{question['method']} {question['host']}{question['path']}"
                for question in self.heard(service)
                if not question["known"]
                and not re.search(r"\.(ico|jpe?g|png|svg|webp)$", question["path"])
            ]

            self.assertEqual(unknown, [], f"{service} did not understand this")

    def clearest(self, words, fits):
        def look():
            found = [
                thing for thing in self.things if fits(thing.name) and not thing.frame.is_empty
            ]
            clear = [
                thing
                for thing in found
                if 60 < thing.frame.middle[1] < self.screen.bottom - self.bar
            ]

            return (clear or found or [None])[-1]

        return self.until(f"something like {words}", look).name

    def starting(self, words):
        return self.clearest(words, lambda name: name.startswith(words))

    def containing(self, words):
        return self.clearest(words, lambda name: words in name)

    def topmost(self, name):
        def look():
            return min(self.shown(name), key=lambda thing: thing.frame.y, default=None)

        return self.until(f"the first {name}", self.settled(look))

    def uncover(self, name):
        found = [thing for thing in self.things if thing.name == name]
        keys = self.keyboard

        if not keys or (found and all(thing.frame.bottom <= keys.y for thing in found)):
            return
        self.drag(self.at(0.5, 0.16), down=-self.screen.height * 0.08)
        self.wait_until_keyboard_leaves()
        self.rest(0.4)

    @property
    def has_wifi(self):
        networks = self.device.shell("dumpsys connectivity | grep NetworkAgentInfo || true")

        return bool(re.search(r"WIFI\S*( |, state: )CONNECTED", networks))

    def join_the_wifi(self):
        def joins():
            self.device.shell("cmd wifi start-scan || true")
            self.rest(2)
            self.device.shell(f"cmd wifi connect-network {WIFI} open || true")
            self.rest(2)
            return self.has_wifi

        self.device.shell(f"settings put global {INTERNET_CHECK} 0; svc wifi enable")
        self.until("the Wi-Fi", joins, 60)

    def forget_the_wifi(self):
        known = self.device.shell("cmd wifi list-networks || true")

        for number in re.findall(r"^(\d+)", known, re.MULTILINE):
            self.device.shell(f"cmd wifi forget-network {number}")

        self.device.shell(f"settings delete global {INTERNET_CHECK}; svc wifi enable")

    def allow_mobile_data(self):
        if self.has_wifi:
            return

        self.wait("Use mobile data")
        self.rest(0.6)
        self.keep("mobile data")
        self.press("Use mobile data")
        self.wait_until_gone("Use mobile data")

    def frame_in(self, package, name):
        return next(
            (
                thing["frame"]
                for thing in self.device.ask(do="look")["things"]
                if package in thing["package"] and name in (thing["name"], thing["value"])
            ),
            None,
        )

    def press_in(self, package, name):
        x, y, width, height = self.until(name, lambda: self.frame_in(package, name))

        self.device.shell(f"input tap {x + width / 2:.0f} {y + height / 2:.0f}")

    def answer(self, answer):
        self.until("the question", lambda: self.frame_in("permission", answer))
        self.rest(0.6)
        self.keep("question")
        self.press_in("permission", answer)
        self.until("the answer", lambda: not self.frame_in("permission", answer))

    def grant_notifications(self):
        if self.version >= ASKS_ABOUT_NOTIFICATIONS:
            self.device.shell(f"pm grant {APP} android.permission.POST_NOTIFICATIONS")

    def skip_without_a_question(self):
        if self.version < ASKS_ABOUT_NOTIFICATIONS:
            self.skipTest("this Android allows notifications without a question")

    def allow_notifications(self):
        if self.version >= ASKS_ABOUT_NOTIFICATIONS:
            self.answer(ALLOW)

    def open_link(self, link):
        given = ",".join(["--silent", *self.arguments])

        self.device.shell(
            "am start -W -a android.intent.action.VIEW -c android.intent.category.BROWSABLE"
            f" -d '{link}' --esa arguments '{given}'"
        )

    def connect_anilist(self):
        self.go_to("Settings")
        self.press("Accounts and sharing")
        self.press("Profiles and accounts, Manage")
        self.wait("Media servers")
        self.rest(0.8)
        self.press("Paste a token instead")
        self.write(TOKEN, "Token")
        self.press("Sign in")
        self.wait("Sign out")
        self.wait_until_keyboard_leaves()
        self.rest(0.6)

    def connect_plex(self):
        self.press("Plex")
        self.until("the page of Plex in the browser", lambda: not self.things, 20)
        self.keep("plex in the browser")
        self.wait("Continue", 30)
        self.rest(0.6)
        self.keep("plex connected")
        self.press_for("Continue", "Add your media")

    def connect(self, brand):
        if brand == "Plex":
            self.connect_plex()
            return

        self.press(brand)
        self.write(f"https://{brand.lower()}.example", "Server address")
        self.write(self.user, "Username")
        self.write(self.password, "Password")
        self.keep("sign in")
        self.press("Sign in")
        self.wait_until_keyboard_leaves()
        self.press_for("Continue", "Add your media")

    def press_for(self, name, words):
        self.press_until(name, lambda: self.says(words))

    def begin(self, server=None):
        self.start()
        self.wait("Get started", 40)
        self.press("Get started")
        self.write(self.person, "Name")
        self.press_for("Continue", "Pick a style")
        self.wait_until_keyboard_leaves()
        self.press_for("Continue", "Connect AniList")
        self.press_for("Skip for now", "Add your media")

        if server:
            self.press("Media server")
            self.connect(server)
            self.press_for("Continue", "Where to start")
        else:
            self.press_for("Skip for now", "Where to start")

        self.press_until("Go to Home", lambda: not self.says("Where to start"))
        self.rest(1)

    @staticmethod
    def name_of(episode):
        return f"Episode {episode + 1}, {EPISODES[episode]}"

    @property
    def progress(self):
        return share_of(next((thing for thing in self.things if thing.name == "Seek"), None))

    def shows(self, ending):
        return any(
            thing.name.endswith(ending) and not thing.frame.is_empty for thing in self.things
        )

    def open_series(self, showing=EPISODES[0]):
        def is_tile(thing):
            return thing.is_button

        self.go_to("Libraries")
        self.reach("Series", is_tile)
        self.press("Series", is_tile)
        self.rest(1.2)
        self.press(self.series, is_tile)
        self.wait(showing)
        self.rest(1)

    def play(self, episode):
        self.reach(f"Play {self.name_of(episode)}")
        self.press(f"Play {self.name_of(episode)}")
        self.wait_for_film()

    @property
    def middle_of_film(self):
        width, height = self.screen.width, self.screen.height

        return height / 2 if width > height else 30 + width * 9 / 32

    @property
    def is_bare_film(self):
        names = {thing.name for thing in self.things if thing.name}

        if "Seek" in names:
            return False

        return len(names) < 5 or bool(names & {"Subtitles", "Picture and sound"})

    def touch_the_picture(self):
        self.tap(self.screen.width / 2, self.middle_of_film + 50)
        self.rest(0.6)

    def wait_for_film(self, after=0.01, limit=30):
        def plays():
            if self.is_bare_film:
                self.touch_the_picture()

            return self.progress > after

        self.until("the film", plays, limit)

    @property
    def film_place(self):
        width, height = self.screen.width, self.screen.height
        film = min(height, width * 9 / 16) * 0.5

        return Frame(width * 0.2, self.middle_of_film - film / 2, width * 0.6, film)

    def see_film(self):
        def is_lit():
            before = self.look(self.film_place)
            self.rest(0.5)
            after = self.look(self.film_place)

            return max(after) > 60 and self.difference(before, after) > 0.3

        self.until("a moving picture", is_lit, 20)

    def wait_for_next(self, episode):
        def plays():
            self.show_controls()

            return self.says(EPISODES[episode]) and 0.005 <= self.progress <= 0.4

        self.until(self.name_of(episode), plays, 30)

    def show_controls(self):
        if {"Seek", "Pause"} <= {thing.name for thing in self.things}:
            self.touch_the_picture()

        def line():
            if shown := self.shown("Seek"):
                return shown[0]
            self.touch_the_picture()

            return next(iter(self.shown("Seek")), None)

        return self.until("the controls", line)

    def press_control(self, *names):
        def press():
            self.show_controls()
            shown = [thing for name in names for thing in self.shown(name)[-1:]]
            if shown:
                self.tap(*self.spot(shown[0]))

            return bool(shown)

        self.until(f"the control {names[0]}", press)

    def pause(self):
        self.press_control("Pause")
        self.until("the pause", lambda: self.shown("Play"))

    def go_on(self):
        self.press_control("Play")
        self.until("the film to go on", lambda: self.shown("Pause"))

    def seek(self, share):
        shown = self.show_controls()
        line = shown.frame
        now = min(0.99, max(0.01, share_of(shown)))

        self.drag(
            (line.x + line.width * now, line.middle[1]), across=line.width * (share - now)
        )

    def leave_film(self):
        self.press_control("Back")
        self.until(
            "the title page", lambda: not self.shown("Seek") and self.shows(" watched")
        )
        self.rest(0.6)

    def leave_series(self):
        self.go_back()
        self.until("the library", lambda: not self.shows(" watched"))
        self.go_back()
        self.rest(0.6)

    def share(self, name, content):
        place = f"{SHARED}/{name}"

        self.device.shell(f"mkdir -p '{os.path.dirname(place)}'")
        self.device.adb("shell", f"cat > '{place}'", input=content)

    def clear_field(self, name):
        field = self.field(name)

        if not field or not field.value:
            return
        self.tap(field.frame.right - 8, field.frame.middle[1])
        self.wait_for_keyboard()
        for _ in field.value:
            self.press_key(67)
        self.until(f"the empty field {name}", lambda: not self.field(name).value)

    def install(self, name, file):
        self.go_to("Extensions")
        self.press("Add repository")
        self.write(f"https://market.example/{file}.json", "Repository address")
        self.press("Add repository")
        self.until("the closed sheet", lambda: not self.field("Repository address"))
        self.wait_until_keyboard_leaves()
        self.press("Browse")
        self.until("the search", lambda: self.field("Search extensions"))
        self.clear_field("Search extensions")
        self.write(name, "Search extensions")
        self.until("the extension", lambda: self.shown("Install"))
        self.rest(0.6)
        self.press("Install")
        self.wait(f"Install {name}?")
        self.wait_until_keyboard_leaves()
        self.rest(0.8)
        self.press("Install")
        self.wait_until_gone(f"Install {name}?")
        self.rest(1)
        self.press("Installed")
        self.until(
            "the installed extension",
            lambda: any(
                thing.name.startswith(name) and not thing.is_field for thing in self.things
            ),
        )
        self.rest(0.6)
