import os
import re
import time
import unittest
from pathlib import Path

from device import APP, SLEEP, WAKE, Frame
from finger_test import ON_ITS_SIDE, UPRIGHT
from stage_test import EPISODES, StageTest

PROPS = os.environ.get("AKARU_PROPS", "")
CLIP = "clip-120.mkv"
FILM = f"/data/local/tmp/{CLIP}"
SYSTEM = "com.android.systemui"
SETTINGS = "com.android.settings"
PERMISSION = "PICTURE_IN_PICTURE"
SWITCH = "Small window when you leave Akaru"
NEXT_BY_ITSELF = "Play the next episode automatically"
PLAY = 126
SWITCH_APPS = 187
PLAYING = "3"
SILENCE, SOUND = ["--silent"], []
A_BLINK = 2.5
SECONDS = 120
NEAR_THE_END = 0.7
ALBUM = "Low Orbit"
CHANNELS = ["Island One", "Tide TV"]
CALLER = "5550100"
SYSTEM_OPENS_IT = 31
WITHOUT_A_HINT = "0x00040000"
UNFOLDED = "1840x2208"


class SmallWindow(StageTest):
    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.device.shell("settings put secure immersive_mode_confirmations confirmed")

    def setUp(self):
        self.allow(True)
        super().setUp()

    def tearDown(self):
        self.allow(True)
        self.device.shell(f"input keyevent {WAKE}; wm dismiss-keyguard")
        super().tearDown()

    def allow(self, allowed):
        self.device.shell(f"appops set {APP} {PERMISSION} {'allow' if allowed else 'ignore'}")

    @property
    def small_window(self):
        stacks = re.split(r"^(?=(?:RootTask|Stack) id=)", self.device.shell("am stack list"), flags=re.M)

        for stack in stacks:
            bounds = re.match(r"\w+ id=\d+ bounds=\[(\d+),(\d+)\]\[(\d+),(\d+)\]", stack)
            if bounds and "mWindowingMode=pinned" in stack and APP in stack:
                left, top, right, bottom = map(int, bounds.groups())

                return self.device.frame([left, top, right - left, bottom - top])

        return None

    @property
    def version(self):
        return int(self.device.shell("getprop ro.build.version.sdk"))

    @property
    def on_top(self):
        words = self.device.shell("dumpsys activity activities | grep -m1 -iE 'resumedActivity[:=]'")

        return re.search(r"([\w.]+)/", words)[1]

    @property
    def film(self):
        words = self.device.shell("cat /proc/uptime; dumpsys media_session")
        found = re.search(
            rf"package={APP}\b.*?state=PlaybackState {{state=\D*(\d+).*?position=(\d+).*?"
            r"speed=([\d.]+), updated=(\d+)",
            words,
            re.S,
        )

        if not found:
            return False, -1

        plays = found[1] == PLAYING
        since = float(words.split()[0]) - int(found[4]) / 1000

        return plays, int(found[2]) / 1000 + (since * float(found[3]) if plays else 0)

    @property
    def plays(self):
        return self.film[0]

    @property
    def place(self):
        return self.film[1]

    def wait_for_small(self):
        self.until("the small window", lambda: self.small_window, 8)
        self.rest(1.2)

        return self.small_window

    def wait_for_large(self):
        self.until("the end of the small window", lambda: not self.small_window, 8)
        self.rest(0.8)

    def leave_for_small(self):
        self.leave_the_app()

        return self.wait_for_small()

    def see_small_film(self, frame):
        inside = Frame(
            frame.x + frame.width * 0.1,
            frame.y + frame.height * 0.1,
            frame.width * 0.8,
            frame.height * 0.8,
        )

        def is_filled():
            before = self.look(inside)
            self.rest(0.5)
            after = self.look(inside)
            edges = [max(after[row * 64 : row * 64 + 64]) for row in (0, 35)]

            return min(edges) > 40 and self.difference(before, after) > 0.3

        self.until("a moving picture that fills the small window", is_filled, 12)

    def buttons(self):
        return {
            thing["name"]: self.device.frame(thing["frame"])
            for thing in self.device.ask(do="look")["things"]
            if thing["package"] == SYSTEM and thing["name"]
        }

    def wait_until_small_rests(self):
        def rests():
            frame = self.small_window
            self.rest(0.5)

            return frame and frame == self.small_window

        self.until("the small window at rest", rests)

    def press_small(self, *names):
        def shown():
            buttons = self.buttons()

            return next((buttons[name] for name in names if name in buttons), None)

        def opened():
            frame = self.small_window

            if not frame or shown():
                return shown()
            self.tap(frame.x + frame.width * 0.12, frame.bottom - frame.height * 0.12)
            self.rest(0.7)

            return shown()

        self.wait_until_small_rests()
        self.tap(*self.until(f"the system's button {names[0]}", opened).middle)

    def wait_for_menu_to_leave(self):
        self.until("the end of the system's buttons", lambda: "Expand" not in self.buttons(), 10)


@unittest.skipUnless(PROPS, "the made-up film is not there")
class FilmTest(SmallWindow):
    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.device.adb("push", str(Path(PROPS) / CLIP), FILM)
        cls.device.shell(f"chmod 644 {FILM}")

    @classmethod
    def tearDownClass(cls):
        cls.device.shell(f"rm -f {FILM}")
        super().tearDownClass()

    def watch(self, sound=SILENCE):
        self.device.start([*sound, "--offline", "--play", FILM])
        self.screen = self.device.screen
        self.wait_for_film()
        self.see_film()

    def test_a_film_goes_on_in_a_small_window_and_comes_back(self):
        self.watch()

        left_at, left = self.place, time.monotonic()
        frame = self.leave_for_small()

        self.see_small_film(frame)
        self.keep("small window")
        self.assertAlmostEqual(self.place, left_at + time.monotonic() - left, delta=A_BLINK)
        self.come_back()
        self.wait_for_large()
        self.assertTrue(self.plays)
        self.assertAlmostEqual(self.place, left_at + time.monotonic() - left, delta=A_BLINK)
        self.see_film()
        self.show_controls()
        self.keep("back again")
        self.assertTrue(self.shown("Pause"))

    def test_the_buttons_of_the_system_move_the_film(self):
        self.watch()
        self.leave_for_small()
        self.press_small("Pause")
        self.until("the pause", lambda: not self.plays, 4)
        self.wait_for_menu_to_leave()
        self.press_small("Play")
        self.until("the film to go on", lambda: self.plays, 4)
        self.wait_for_menu_to_leave()

        before, began = self.place, time.monotonic()

        self.press_small("Forward 10 seconds")
        self.keep("buttons of the system")
        self.until(
            "ten seconds more",
            lambda: abs(self.place - before - 10 - (time.monotonic() - began)) < A_BLINK,
            5,
        )
        self.wait_for_menu_to_leave()
        self.press_small("Back 10 seconds")
        self.until(
            "ten seconds less",
            lambda: abs(self.place - before - (time.monotonic() - began)) < A_BLINK,
            5,
        )

    def test_the_cross_pauses_and_keeps_the_place(self):
        self.watch()
        self.leave_for_small()
        self.press_small("Close", "Dismiss")
        self.wait_for_large()
        self.until("the pause", lambda: not self.plays, 4)

        place = self.place

        self.rest(1.5)
        self.assertEqual(self.place, place)
        self.come_back()
        self.show_controls()
        self.keep("back after the cross")
        self.assertTrue(self.shown("Play"))
        self.assertAlmostEqual(self.place, place, delta=1)

    def test_the_window_closes_when_the_film_is_over(self):
        self.watch()
        self.seek(0.94)
        self.leave_for_small()
        self.until("the end of the small window", lambda: not self.small_window, 20)
        self.assertNotEqual(self.on_top, APP)
        self.assertFalse(self.plays)

    def test_a_paused_film_opens_no_small_window(self):
        self.watch()
        self.pause()
        self.leave_the_app()
        self.rest(A_BLINK)
        self.assertIsNone(self.small_window)

    def test_the_button_opens_the_small_window_upright_and_on_its_side(self):
        self.watch()
        self.press_control("Picture in picture")
        self.see_small_film(self.wait_for_small())
        self.come_back()
        self.wait_for_large()

        upright = self.screen

        self.turn(ON_ITS_SIDE)
        self.rest(1.2)
        self.press_control("Picture in picture")
        self.see_small_film(self.wait_for_small())
        self.turn(UPRIGHT)
        self.until("the upright screen", lambda: self.device.screen == upright)

    def test_a_dark_screen_pauses_the_small_window(self):
        self.watch(SOUND)
        small = self.leave_for_small()
        self.device.shell(f"input keyevent {SLEEP}")
        self.until("the pause", lambda: not self.plays, 4)
        self.device.shell(f"input keyevent {WAKE}; wm dismiss-keyguard")
        self.rest(A_BLINK)
        self.assertFalse(self.plays)
        self.device.shell(f"input keyevent {PLAY}")
        self.until("the film to go on", lambda: self.plays, 6)
        self.see_small_film(small)

    def test_the_app_switcher_leads_to_the_small_window(self):
        self.watch()
        self.device.shell(f"input keyevent {SWITCH_APPS}")
        self.rest(A_BLINK)
        self.see_small_film(self.leave_for_small())
        self.assertTrue(self.plays)

    def test_another_app_leaves_the_film_in_a_small_window(self):
        self.watch()
        self.device.shell("am start -W -a android.settings.SETTINGS")
        self.see_small_film(self.wait_for_small())
        self.assertTrue(self.plays)

    def test_a_call_pauses_the_small_window_until_it_ends(self):
        self.addCleanup(self.device.adb, "emu", "gsm", "cancel", CALLER)
        self.watch(SOUND)
        self.leave_for_small()
        self.device.adb("emu", "gsm", "call", CALLER)
        self.until("the pause", lambda: not self.plays, 10)
        self.keep("call")
        self.device.adb("emu", "gsm", "cancel", CALLER)
        self.until("the film to go on", lambda: self.plays, 10)
        self.assertTrue(self.small_window)

    def test_a_device_that_does_not_say_who_left_opens_it_too(self):
        if self.version >= SYSTEM_OPENS_IT:
            self.skipTest("this Android opens the small window itself")
        self.watch()
        self.device.shell(f"am start -W -f {WITHOUT_A_HINT} -a android.settings.SETTINGS")
        self.see_small_film(self.wait_for_small())
        self.assertTrue(self.plays)

    def test_the_device_turns_under_the_small_window(self):
        self.watch()
        self.device.shell("am start -W -a android.settings.SETTINGS")
        self.wait_for_small()
        self.turn(UPRIGHT)
        self.rest(1.5)

        upright = self.device.screen

        self.turn(ON_ITS_SIDE)
        self.rest(1.5)
        self.see_small_film(self.small_window)
        self.keep("small on its side")
        self.come_back()
        self.wait_for_large()
        self.screen = self.device.screen
        self.see_film()
        self.assertTrue(self.plays)
        self.turn(UPRIGHT)
        self.until("the upright screen", lambda: self.device.screen == upright)
        self.screen = upright
        self.see_film()

    def test_a_phone_unfolds_and_folds_under_the_small_window(self):
        if self.version < SYSTEM_OPENS_IT:
            self.skipTest("this Android shrinks a larger screen into the middle of its own")
        self.addCleanup(self.device.shell, "wm size reset")
        self.watch()

        folded = self.screen

        self.leave_for_small()
        self.device.shell(f"wm size {UNFOLDED}")
        self.until("the unfolded screen", lambda: self.device.screen != folded)
        self.rest(A_BLINK)
        self.see_small_film(self.small_window)
        self.keep("unfolded")
        self.come_back()
        self.wait_for_large()
        self.screen = self.device.screen
        self.see_film()
        self.leave_for_small()
        self.device.shell("wm size reset")
        self.until("the folded screen", lambda: self.device.screen == folded)
        self.rest(A_BLINK)
        self.see_small_film(self.small_window)
        self.come_back()
        self.wait_for_large()
        self.screen = folded
        self.see_film()
        self.assertTrue(self.plays)

    def test_a_forbidden_small_window_leads_to_the_page_that_allows_it(self):
        self.watch()
        self.allow(False)
        self.leave_the_app()
        self.rest(A_BLINK)
        self.assertIsNone(self.small_window)
        self.assertFalse(self.plays)
        self.come_back()
        self.go_on()
        self.press_control("Picture in picture")
        self.until("the page of the system", lambda: self.on_top == SETTINGS, 8)
        self.rest(1)
        self.keep("page of the system")


class EpisodeTest(SmallWindow):
    def switch(self, setting):
        self.go_to("Settings")
        self.press("Playback")
        self.reach(setting)
        self.keep("setting")
        self.press(setting)
        self.rest(0.6)
        self.go_back()

    def watch(self):
        self.open_series()
        self.play(0)
        self.see_film()

    def test_the_server_hears_of_the_small_window_and_the_next_episode_plays_there(self):
        self.begin("Jellyfin")
        self.switch(NEXT_BY_ITSELF)
        self.watch()
        self.seek(NEAR_THE_END)
        self.until("the new place", lambda: abs(self.place / SECONDS - NEAR_THE_END) < 0.06)
        self.leave_for_small()
        self.tell_stage("forget")
        self.press_small("Pause")
        self.until(
            "a report while the window is small",
            lambda: self.told("jellyfin", "/Sessions/Playing/Progress"),
            8,
        )
        self.wait_for_menu_to_leave()
        self.press_small("Play")
        self.until("the next episode", lambda: self.plays and 0 < self.place < 12, 45)
        self.see_small_film(self.small_window)
        self.keep("next episode")
        self.come_back()
        self.wait_for_large()
        self.assertTrue(self.plays)
        self.show_controls()
        self.assertTrue(self.says(EPISODES[1]))

    def test_nothing_opens_by_itself_when_it_is_turned_off(self):
        self.begin("Jellyfin")
        self.switch(SWITCH)
        self.watch()
        self.leave_the_app()
        self.rest(A_BLINK)
        self.assertIsNone(self.small_window)
        self.assertFalse(self.plays)
        self.come_back()
        self.go_on()
        self.press_control("Picture in picture")
        self.see_small_film(self.wait_for_small())


class ChannelTest(SmallWindow):
    def watch(self):
        self.go_to("Settings")
        self.press("Library and servers")
        self.reach("Show Live TV")
        self.press("Show Live TV")
        self.rest(0.8)
        self.go_to("Live TV")
        self.wait(CHANNELS[0])
        self.press("Channels")
        self.press(f"Watch {CHANNELS[0]}")
        self.until("the channel", lambda: self.shown("Pause") or self.shown("Back"), 30)
        self.see_film()

    def test_a_channel_goes_on_in_a_small_window_and_changes_there(self):
        self.begin("Jellyfin")
        self.watch()
        self.see_small_film(self.leave_for_small())
        self.press_small("Next")
        self.wait_for_menu_to_leave()
        self.see_small_film(self.small_window)
        self.keep("another channel")
        self.come_back()
        self.wait_for_large()
        self.see_film()
        self.show_controls()
        self.assertTrue(self.says(CHANNELS[1]))


class MusicTest(SmallWindow):
    def find_album(self):
        return next(
            (thing.name for thing in self.things if thing.is_button and thing.name.startswith(ALBUM)),
            None,
        )

    def test_music_opens_no_small_window(self):
        self.begin("Jellyfin")
        self.go_to("Music")
        self.press("Albums")
        self.rest(1)
        self.press(self.until("the album", self.find_album))
        self.rest(1)
        self.press("Play")
        self.until("the song", lambda: self.plays)
        self.leave_the_app()
        self.rest(A_BLINK)
        self.assertIsNone(self.small_window)
        self.assertTrue(self.plays)
