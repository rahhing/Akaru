import time
from dataclasses import replace

from finger_test import ON_ITS_SIDE
from stage_test import StageTest

SECONDS = 120
LOOKS = ("Islands", "Floating", "Big type")


class PlayerTest(StageTest):
    fills_the_screen = False

    @property
    def place(self):
        if not self.shown("Seek"):
            self.show_controls()

        return self.progress * SECONDS

    def until_place(self, wanted, room=3):
        self.until(f"second {wanted:.0f}", lambda: abs(self.place - wanted) < room)

    def on_the_film(self, across):
        return self.screen.width * across, self.film_place.middle[1]

    def beside_the_buttons(self, across):
        x, y = self.on_the_film(across)
        aside = self.film_place.height * 0.4

        return x, y - aside if self.screen.width > self.screen.height else y + aside

    def tap_twice(self, across):
        for _ in range(2):
            self.tap(*self.on_the_film(across))

    def open_the_film(self):
        self.begin("Jellyfin")
        self.open_series()
        self.play(0)
        self.see_film()

    def test_fingers_on_the_film_jump_seek_and_hurry(self):
        self.open_the_film()
        self.pause()
        self.rest(0.6)

        wanted = self.place + 10

        self.tap_twice(0.85)
        self.until_place(wanted)
        self.keep("two taps at the right")
        self.rest(0.8)
        self.tap_twice(0.15)
        self.until_place(wanted - 10)
        self.rest(0.8)

        before = self.place

        self.drag(self.beside_the_buttons(0.3), across=self.screen.width * 0.4)
        self.until("the drag", lambda: self.place > before + 12)
        self.keep("a drag across")
        self.go_on()
        self.rest(0.6)

        before, since = self.place, time.monotonic()

        still = self.beside_the_buttons(0.5)
        self.device.touch([[0, *still], [5000, *still]])

        speed = (self.place - before) / (time.monotonic() - since)

        self.keep("after holding")
        self.assertGreater(speed, 1.2, "holding did not play faster")

    def test_the_picture_fills_the_screen_and_locks(self):
        self.open_the_film()
        if not self.is_laid:
            self.press_control("Full screen")
            if self.is_tablet:
                self.see_an_upright_tablet_filled()
                self.press_control("Full screen")
                self.turn(ON_ITS_SIDE)
                self.until("the whole screen", self.has_the_whole_screen)
            self.until("the turn", self.is_wide)
        self.rest(1)
        self.see_film()
        self.show_controls()
        self.keep("full screen")
        if self.is_tablet:
            return
        self.press_control("Lock the controls")
        self.wait_until_gone("Lock the controls")
        self.tap(*self.at(0.5, 0.5))
        self.wait("Unlock the controls")
        self.keep("locked")
        self.assertFalse(self.shown("Pause"))
        self.until("the open lock", self.unlocks)
        self.press_control("Exit full screen")
        self.until("the upright player", lambda: not self.is_wide())
        self.rest(1)
        self.see_film()
        self.drag((self.screen.width * 0.3, self.screen.y + 90), down=260)
        self.until(
            "the title page", lambda: not self.shown("Seek") and self.shows(" watched")
        )
        self.keep("pulled away")

    @property
    def film_place(self):
        place = super().film_place
        middle = self.screen.height / 2

        return replace(place, y=middle - place.height / 2) if self.fills_the_screen else place

    def see_an_upright_tablet_filled(self):
        self.fills_the_screen = True
        self.until("the whole screen", self.has_the_whole_screen)
        self.rest(1)
        self.see_film()
        self.assertFalse(self.is_wide(), "the tablet was turned")
        self.keep("full screen upright")
        self.press_control("Exit full screen")

        self.fills_the_screen = False
        self.rest(1)
        self.see_film()
        self.assertFalse(self.is_wide(), "the tablet stayed turned")
        self.keep("out of the full screen")

    def unlocks(self):
        button = self.shown("Unlock the controls")
        place = self.spot(button[-1]) if button else self.at(0.5, 0.5)

        self.tap(*place)
        self.rest(0.4)

        return not self.says("The controls are locked")

    def has_the_whole_screen(self):
        window = next(iter(self.things), None)

        return window is not None and window.frame == self.device.screen

    def is_wide(self):
        self.screen = self.device.screen

        return self.screen.width > self.screen.height

    @property
    def chosen_look(self):
        things = self.things
        written = (thing.value for thing in things if thing.name == "Controls" and thing.value)
        lit = (thing.name for thing in things if thing.name in LOOKS and thing.is_chosen)

        return next(written, "") or next(lit, "")

    def choose_look(self, look):
        def is_menu(thing):
            return thing.kind == "Spinner"

        if self.shown("Controls", is_menu):
            self.press("Controls", is_menu)
            self.rest(0.6)
        self.press(look)
        self.until(f"the look {look}", lambda: self.chosen_look == look)

    def test_every_look_of_the_controls(self):
        self.begin("Jellyfin")
        for look in LOOKS:
            self.go_to("Settings")
            self.press("Playback")
            self.wait("How the buttons are laid out over the video.")
            self.rest(0.8)
            self.choose_look(look)
            self.rest(0.6)
            self.open_series()
            self.play(0)
            self.see_film()
            self.show_controls()
            self.keep(f"controls {look}")
            self.leave_film()
            self.leave_series()
