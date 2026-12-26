from device import APP
from finger_test import ON_ITS_SIDE, UPRIGHT, FingerTest

GOES_BACK_WITH_A_SWIPE = 29

PLACES = [
    ("Stats", "Time spent watching"),
    ("Extensions", "No extensions installed"),
    ("Match inbox", "Library folders"),
    ("Libraries", "On this device"),
    ("Discover", "Placeholder title 1"),
    ("Schedule", "Following"),
    ("Manga", "Offline mode is on"),
    ("Novels", "Light novels"),
    ("Music", "No artists yet"),
    ("My lists", "Watching"),
    ("Downloads", "Nothing is downloading"),
    ("Settings", "Look and feel"),
    ("Home", "Continue watching"),
]
SECTIONS = [
    ("Look and feel", "Changes how the whole app looks."),
    ("Home", "Choose how Home looks."),
    ("Library and servers", "Akaru watches these folders for new files."),
    ("Media sources", "A debrid service turns torrents into fast streams and downloads."),
    ("Playback", "How the buttons are laid out over the video."),
    ("Reading", "Choose a voice for books and novels."),
    ("Streaming and downloads", "Prefer dubbed episodes"),
    ("Accounts and sharing", "Profiles and trackers"),
    ("About", "Third-party licenses"),
]
STYLES = ["Cover", "Cinema", "Big type", "Mosaic", "List", "Today", "Full picture"]
WIDE_STYLES = ["Poster", "Cinema", "Big type", "Mosaic", "Stage", "Floating"]
FEATURED = [
    "Glass Harbor",
    "Orbit of Ash",
    "The Last Lantern",
    "Paper Moons",
    "Rook Line",
    "Garden of Borrowed Hours",
    "Signal from Tomorrow",
    "Halfway to Winter",
    "Blue Meridian",
    "Under the Quiet Sky",
    "Clockwork District",
    "Echo Atlas",
]
TURNED = [
    ("home", "Glass Harbor"),
    ("library", "Glass Harbor"),
    ("title", "0 of 12 watched"),
    ("my-lists", "Watching"),
    ("settings", "Look and feel"),
]


class PlacesTest(FingerTest):
    def test_every_place_opens_from_the_sheet(self):
        self.start()
        self.wait("Glass Harbor", 40)

        for place, words in PLACES:
            self.go_to(place)
            self.until(f"the bar of {place}", lambda: self.is_at(place))
            self.wait(words)
            self.rest(0.8)
            self.keep(f"place {place}")

    def test_every_section_of_settings_opens_and_back_returns(self):
        self.start("--route", "settings")
        self.wait("Accounts and sharing", 40)

        for section, words in SECTIONS:
            self.press_on_the_page(section)
            self.wait(words)
            self.rest(0.6)
            self.keep(f"settings {section}")
            if self.is_tablet:
                continue

            self.go_back()
            self.wait_until_gone(words)
            self.wait("Accounts and sharing")

    def test_spotlight_finds_a_title_and_back_returns_home(self):
        self.start()
        self.wait("Glass Harbor", 40)
        self.press("Search")
        self.write("orbit", "Search")
        self.wait("Orbit of Ash")
        self.rest(0.8)
        self.keep("spotlight")
        self.press("Details")
        self.wait("0 of 12 watched")
        self.rest(0.8)
        self.keep("title")
        self.go_back()
        self.wait("Continue watching")
        self.until("the bar of Home", lambda: self.is_at("Home"))

    def test_every_style_on_home(self):
        self.start()
        self.wait("Glass Harbor", 40)

        for name in WIDE_STYLES if self.is_laid else STYLES:
            self.open_the_menu_of_home()
            self.press("Change style")
            self.wait(f"{name}, ")
            self.rest(0.6)

            style = next(
                thing.name for thing in self.things if thing.name.startswith(f"{name}, ")
            )

            self.press(style)
            self.rest(1)
            self.press("Done")
            self.wait_until_gone(style)
            self.rest(1.2)
            if not self.is_laid:
                self.go_to_the_top()
            self.keep(f"home {name}")

            things = self.things

            self.assertTrue(any(thing.says(title) for thing in things for title in FEATURED), name)

    def test_back_leaves_the_app_on_home(self):
        self.start()
        self.wait("Glass Harbor", 40)
        self.go_back()
        self.until("the home screen of the device", lambda: not self.things)


class WritingTest(FingerTest):
    def test_each_letter_counts_at_once(self):
        self.start()
        self.wait("Glass Harbor", 40)
        self.press("Search")
        self.wait_for_keyboard()
        self.rest(1)
        self.tap_out("orb")
        self.until("three letters", lambda: self.holds_letters("Search", "orb"))
        self.wait("Orbit of Ash")
        self.rest(0.8)
        self.keep("three letters")
        self.tap_out("it")
        self.until("five letters", lambda: self.holds_letters("Search", "orbit"))
        self.press("Details")
        self.wait("0 of 12 watched")

    def test_the_keyboard_corrects_no_address(self):
        self.start("--route", "settings")
        self.wait("Library and servers", 40)
        self.press("Library and servers")
        self.reach("Requests, Manage", across=0.7 if self.is_tablet else 0.5)
        self.press("Requests, Manage")
        self.tap_field("Server address")
        self.rest(1)
        self.tap_out("jellyfin ")
        self.until(
            "the word as it was written",
            lambda: self.holds_letters("Server address", "jellyfin "),
        )
        self.keep("a word no dictionary has")


class TurningTest(FingerTest):
    def test_a_turn_keeps_what_is_open(self):
        for route, words in TURNED:
            self.start("--route", route)
            self.wait(words, 40)
            self.rest(0.8)
            self.turn(ON_ITS_SIDE)
            self.rest(1)
            self.keep(f"side {route}")
            self.assertTrue(self.says(words), f"{route} lost its words")
            self.turn(UPRIGHT)
            self.wait(words)


class LeavingTest(FingerTest):
    def test_the_app_comes_back_where_it_was(self):
        self.start("--route", "title")
        self.wait("0 of 12 watched", 40)
        self.leave_the_app()
        self.until("the home screen of the device", lambda: not self.things)
        self.rest(2)
        self.come_back()
        self.wait("0 of 12 watched")
        self.rest(0.8)
        self.keep("back again")

    def test_the_system_ends_the_app_and_it_starts_again(self):
        self.start()
        self.wait("Glass Harbor", 40)
        self.leave_the_app()
        self.until("the home screen of the device", lambda: not self.things)
        self.until("the end of the app", self.is_ended, 40)
        self.come_back()
        self.wait("Glass Harbor", 40)
        self.rest(1)
        self.keep("after the system ended it")

    def is_ended(self):
        self.device.shell(f"am kill {APP}")

        return not self.device.shell(f"pidof {APP} || true").strip()


class SystemTest(FingerTest):
    def tearDown(self):
        self.device.shell("cmd uimode night yes")
        super().tearDown()

    def test_light_and_dark_of_the_system(self):
        self.device.shell("cmd uimode night no")
        self.start()
        self.wait("Glass Harbor", 40)
        self.rest(1)
        self.keep("home with a light system")
        self.press("Search")
        self.wait_for_keyboard()
        self.rest(1)
        self.keep("search with a light system")
        self.go_back()
        self.wait_until_keyboard_leaves()
        self.device.shell("cmd uimode night yes")
        self.rest(2)
        self.keep("dark system")
        self.assertTrue(self.things, "the app is gone")

    def test_a_swipe_from_the_edge_goes_back(self):
        if self.version < GOES_BACK_WITH_A_SWIPE:
            self.skipTest("this Android has no swipe from the edge")

        self.start("--route", "settings")
        self.wait("Accounts and sharing", 40)
        self.rest(0.6)
        self.press("Playback")
        self.wait("How the buttons are laid out over the video.")
        self.rest(0.8)

        middle = self.screen.height * 0.5

        self.device.touch([[0, 1, middle], [220, self.screen.width * 0.6, middle]])
        self.until(
            "the page before",
            lambda: not self.says("How the buttons are laid out over the video."),
        )
        self.rest(0.6)
        self.keep("after the back gesture")
