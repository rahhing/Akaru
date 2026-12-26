import os
import re
import time
import unittest
from pathlib import Path

from device import APP, BACK, HOME, Device, Frame

UPRIGHT, ON_ITS_SIDE = 0, 1
PIECE = 24
STILL = 0.8
KEYS = {" ": "space"}
SCALES = "window_animation_scale", "transition_animation_scale", "animator_duration_scale"


def place_of(thing):
    return round(thing.frame.x), round(thing.frame.y)


class FingerTest(unittest.TestCase):
    arguments = ("--offline",)
    device = None

    @classmethod
    def setUpClass(cls):
        cls.device = Device()
        cls.device.open()

    @classmethod
    def tearDownClass(cls):
        cls.device.close()

    def setUp(self):
        self.keyboard = None
        self.last_tap = None
        self.device.shell("logcat -c")
        self.device.shell(f"pm clear {APP}")
        self.turn(UPRIGHT)

    def tearDown(self):
        crashes = self.crashes()

        self.turn(UPRIGHT)
        self.end_the_app()
        self.assertEqual(crashes, "", "the app ended by itself")

    def crashes(self):
        crash = self.device.shell("logcat -d -b crash -v brief").strip()
        panic = self.device.shell(
            "logcat -d -v brief RustStdoutStderr:V '*:S' | grep -A3 panicked || true"
        ).strip()

        return f"{crash if APP in crash else ''}\n{panic}".strip()

    def start(self, *more):
        self.device.start(["--silent", *self.arguments, *more])
        self.screen = self.device.screen

    def without_animations(self):
        for scale in SCALES:
            before = self.device.shell(f"settings get global {scale}").strip()
            usual = 1 if before == "null" else before

            self.addCleanup(self.device.shell, f"settings put global {scale} {usual}")
            self.device.shell(f"settings put global {scale} 0")

    @property
    def version(self):
        return int(self.device.shell("getprop ro.build.version.sdk"))

    @property
    def is_tablet(self):
        return min(self.screen.width, self.screen.height) >= 600

    @property
    def is_laid(self):
        return self.is_tablet and self.screen.width > self.screen.height

    @property
    def bar(self):
        return 24 if self.is_laid else 104

    @property
    def top(self):
        return self.screen.y + 110

    @property
    def page(self):
        return Frame(
            self.screen.width * 0.2,
            self.screen.height * 0.25,
            self.screen.width * 0.6,
            self.screen.height * 0.5,
        )

    @property
    def things(self):
        things, self.keyboard = self.device.look()

        return things

    @property
    def places(self):
        return [(thing.name, place_of(thing)) for thing in self.things]

    @property
    def foot(self):
        return self.keyboard.y if self.keyboard else self.screen.bottom - self.bar

    def spot(self, thing):
        x, y = thing.frame.middle
        foot = self.foot

        if thing.frame.y < foot - 12 and thing.frame.bottom > foot:
            y = (thing.frame.y + foot) / 2

        return min(max(x, self.screen.x + 4), self.screen.right - 4), y

    def shown(self, name, fits=lambda thing: True):
        things = self.things
        free = Frame(
            0, 0, self.screen.width, self.keyboard.y if self.keyboard else self.screen.height
        )

        return [
            thing
            for thing in things
            if thing.name == name
            and not thing.frame.is_empty
            and thing.frame.meets(free)
            and free.holds(self.spot(thing))
            and fits(thing)
        ]

    def says(self, words):
        return any(thing.says(words) for thing in self.things)

    def until(self, what, ready, seconds=15):
        end = time.monotonic() + seconds

        while True:
            found = ready()
            if found:
                return found
            if time.monotonic() > end:
                self.keep(f"stuck {what}")
                self.tell(f"stuck {what}")
                self.fail(f"waited for {what}")
            time.sleep(0.1)

    def comes(self, ready, seconds):
        end = time.monotonic() + seconds

        while time.monotonic() < end:
            if ready():
                return True
            self.rest(0.1)

        return False

    def rest(self, seconds):
        time.sleep(seconds)

    def wait(self, words, seconds=15):
        self.until(f"the words {words}", lambda: self.says(words), seconds)

    def wait_until_gone(self, words, seconds=15):
        self.until(f"the end of {words}", lambda: not self.says(words), seconds)

    def settled(self, look, seconds=STILL):
        last, since = None, 0

        def still():
            nonlocal last, since

            seen, now = look(), time.monotonic()

            if seen is None or last is None or place_of(seen) != place_of(last):
                since = now
            last = seen

            return seen if seen and now - since >= seconds else None

        return still

    def find(self, name, seconds=15, fits=lambda thing: True):
        def look():
            shown = self.shown(name, fits)

            return shown[-1] if shown else None

        return self.until(name, self.settled(look), seconds)

    def tap(self, x, y):
        self.last_tap = x, y
        self.device.touch([[0, x, y], [40, x, y]])

    def at(self, across, down):
        return self.screen.width * across, self.screen.height * down

    def press(self, name, fits=lambda thing: True):
        self.tap(*self.spot(self.find(name, fits=fits)))

    def press_until(self, name, ready):
        self.press(name)
        for _ in range(2):
            if self.comes(ready, 6) or not self.shown(name):
                break
            print(f"nothing happened, pressing {name} again", end=" ", flush=True)
            self.press(name)
        self.until(f"what follows {name}", ready)

    def hold(self, name, seconds=0.8):
        x, y = self.spot(self.find(name))

        self.device.touch([[0, x, y], [int(seconds * 1000), x, y]])

    def drag(self, start, across=0, down=0, flung=False):
        x, y = start
        end = x + across, y + down

        if flung:
            self.device.touch([[0, x, y], [140, *end]])
        else:
            self.device.touch([[0, x, y], [450, *end], [650, *end]])
        self.rest(0.2)

    def pinch(self, apart_from, apart_to):
        x, y = self.at(0.5, 0.5)
        fingers = [
            [[0, x, y + side * apart_from / 2], [500, x, y + side * apart_to / 2]]
            for side in (-1, 1)
        ]

        self.device.touch(*fingers)

    def reach(self, name, fits=lambda thing: True, across=0.5):
        top = self.screen.height * 0.15
        clear = Frame(
            0, top, self.screen.width, self.screen.height - self.bar - 12 - top
        )

        def look():
            return next(
                (
                    thing
                    for thing in self.things
                    if thing.name == name and fits(thing) and clear.holds(thing.frame.middle)
                ),
                None,
            )

        way = -1

        for _ in range(24):
            if look():
                return self.until(name, self.settled(look))

            before = self.places
            self.drag(self.at(across, 0.5 - way * 0.15), down=way * self.screen.height * 0.3)
            if self.places == before:
                way = -way
        self.keep(f"no {name}")
        self.tell(f"no {name}")
        self.fail(f"found no {name}")

    def field(self, name):
        return next(
            (
                thing
                for thing in reversed(self.things)
                if thing.is_field and (thing.name == name or thing.name.startswith(f"{name},"))
            ),
            None,
        )

    def holds_letters(self, name, letters):
        field = self.field(name)

        return field is not None and field.value.lower() == letters

    def is_written_in(self, name):
        field = self.field(name)

        return field is not None and field.is_focused

    def tap_field(self, name):
        look = self.settled(lambda: self.field(name))

        self.tap(*self.spot(self.until(f"the field {name}", look)))
        if not self.comes(lambda: self.has_keyboard, 3):
            self.tap(*self.spot(self.until(f"the field {name}", look)))
            self.wait_for_keyboard()

    def writes_elsewhere(self, name):
        self.rest(0.4)

        return not self.is_written_in(name) and any(thing.is_focused for thing in self.things)

    def write(self, text, name):
        self.tap_field(name)
        if self.writes_elsewhere(name):
            self.tap_field(name)
        self.until(f"the cursor in {name}", lambda: self.is_written_in(name))
        for start in range(0, len(text), PIECE):
            self.device.ask(do="type", text=text[start : start + PIECE])

        def is_written():
            field = self.field(name)

            return field is None or field.is_secret or text.strip() in field.value

        self.until(f"{text} in {name}", is_written)

    def tap_out(self, text):
        for letter in text:
            key = self.until(f"the key {letter}", lambda: self.device.keys().get(KEYS.get(letter, letter)))

            self.tap(*key.middle)
            self.rest(0.15)

    @property
    def has_keyboard(self):
        return self.things and self.keyboard

    def wait_for_keyboard(self):
        self.until("the keyboard", lambda: self.has_keyboard, 8)

    def wait_until_keyboard_leaves(self):
        self.until("the end of the keyboard", lambda: self.things and not self.keyboard, 8)
        self.rest(0.8)

    def press_key(self, key):
        self.device.shell(f"input keyevent {key}")

    def go_back(self):
        self.press_key(BACK)

    def end_the_app(self):
        self.device.shell(f"am force-stop {APP}")

    def leave_the_app(self):
        self.press_key(HOME)

    def come_back(self):
        self.device.shell(f"am start -W -n {APP}/.AkaruActivity")

    def turn(self, side):
        will_be_wide = self.device.is_wide != (side == ON_ITS_SIDE)
        self.device.ask(do="turn", side=side)
        end = time.monotonic() + 8

        while time.monotonic() < end:
            self.screen = self.device.screen
            is_wide = self.screen.width > self.screen.height
            if is_wide == will_be_wide or side == UPRIGHT:
                return
            self.rest(0.1)
        self.fail("the device did not turn")

    @property
    def pictures(self):
        folder = Path(os.environ.get("AKARU_PICTURES", "target/android-pictures"))

        folder.mkdir(parents=True, exist_ok=True)

        return folder

    def file(self, name, ending):
        test = self.id().rsplit(".")[-1].removeprefix("test_")
        plain = re.sub(r"[^\w]+", "-", f"{test}-{name}")

        return self.pictures / f"{plain}.{ending}"

    def keep(self, name):
        self.device.picture().store(self.file(name, "png"))

    def tell(self, name):
        lines = []

        if self.last_tap:
            x, y = self.last_tap
            lines.append(f"last tap\t{x:.0f},{y:.0f}")
        for thing in self.things:
            if thing.name or thing.value:
                frame = thing.frame
                place = f"{frame.x:.0f},{frame.y:.0f} {frame.width:.0f}x{frame.height:.0f}"
                chosen = "\t*" if thing.is_chosen else ""
                lines.append(f"{thing.kind}\t{place}\t{thing.name}\t{thing.value}{chosen}")
        self.file(name, "txt").write_text("\n".join(lines))

    def look(self, frame):
        density = self.device.density
        frame = Frame(
            frame.x * density, frame.y * density, frame.width * density, frame.height * density
        )

        return self.device.picture().greys(frame)

    @staticmethod
    def difference(before, after):
        return sum(abs(one - two) for one, two in zip(before, after)) / len(before)

    def is_in_top_bar(self, thing):
        return thing.is_button and thing.frame.bottom < self.top

    def is_tab(self, thing):
        return thing.frame.y > self.screen.bottom - 130 and thing.frame.width < 200

    def tab(self, name):
        return next(
            (
                thing
                for thing in self.things
                if thing.is_button and thing.name == name and self.is_tab(thing)
            ),
            None,
        )

    def own(self):
        pictures = [
            thing
            for thing in self.things
            if thing.is_button
            and thing.name.endswith(" everything else")
            and not thing.frame.is_empty
        ]

        return pictures[-1] if pictures else None

    def title(self):
        if not self.is_laid:
            return self.own()

        links = [thing for thing in self.things if self.is_in_top_bar(thing)]
        chosen = [link for link in links if link.is_chosen]

        return next(iter(chosen or [link for link in links if link.name == "More"]), None)

    def is_at(self, place):
        if self.is_laid:
            return any(
                thing.is_chosen or thing.frame.y > self.top for thing in self.shown(place)
            )

        tab = self.tab(place)

        if tab:
            return tab.is_chosen

        return any(thing.frame.y < 200 for thing in self.shown(place))

    def is_on_the_page(self, thing):
        return thing.frame.y > self.top if self.is_laid else not self.is_tab(thing)

    def press_on_the_page(self, name):
        self.press(name, self.is_on_the_page)

    def show_places(self):
        home = None if self.is_laid or self.title() else self.tab("Home")

        if home:
            self.tap(*home.frame.middle)

        bar = self.until("the bar", self.title)

        self.tap(*bar.frame.middle)
        self.until("the places", lambda: self.shown("My lists"))
        self.rest(0.4)

    def open_the_menu_of_home(self):
        if not self.shown("Home menu"):
            self.reach("Home menu")
        self.press("Home menu")

    def go_to_the_top(self):
        for _ in range(5):
            self.drag(self.at(0.5, 0.35), down=self.screen.height * 0.5)
        self.rest(0.4)

    def go_along_the_top(self, place):
        self.until("the bar", self.title)

        links = self.shown(place, self.is_in_top_bar)

        if not links:
            self.press("More", self.is_in_top_bar)
            links = [self.find(place, fits=lambda thing: thing.is_button)]
        self.tap(*links[0].frame.middle)

    def go_to(self, place):
        if self.is_laid:
            self.go_along_the_top(place)
            return

        tab = self.tab(place)

        if tab:
            self.tap(*tab.frame.middle)
            return

        self.show_places()
        self.press(place, lambda thing: thing.is_button)
        self.rest(0.4)
