from device import ENTER
from finger_test import ON_ITS_SIDE, FingerTest
from stage_test import StageTest

CARD = "Orbit of Ash, Episode 3"
FIRST_EPISODE = "Play Episode 1, A Door Left Open"
LAST_EPISODE = "Play Episode 12, First Light"
FILM = "Signal Over the Sound"
LINK = "https://video.example/watch/42"
RELATED = "Lanterns at Low Tide"
LIGHT = 150
DOWNLOADS = [
    ("Saved", "Nothing saved offline yet"),
    ("Rules", "No download rules yet"),
    ("Trip", "Take your next episodes with you"),
    ("Connections", "Check servers"),
    ("Queue", "Nothing is downloading"),
]
PANELS = [
    ("Pick for tonight", "Up to three titles you can play right now."),
    ("Smart shelves", "Choose what goes on the shelf"),
    ("Playlists", "There are no video playlists on your servers."),
    ("Queue", "The queue is empty."),
]
PLACES = [
    "Libraries", "Discover", "Schedule", "My lists", "Downloads", "Manga", "Novels", "Music",
    "Extensions", "Match inbox", "Stats", "Settings",
]
NOVELS = [
    ("Web novels", ["The Midnight Atlas", "A Garden in Winter"]),
    ("Light novels", ["Harbour Nine After School", "My Neighbour Keeps a Lighthouse"]),
]


class TitleTest(FingerTest):
    def open_the_title(self):
        self.start("--route", "title")
        self.wait("0 of 12 watched", 40)
        self.rest(0.8)

    def test_episodes_and_details_of_a_title(self):
        self.open_the_title()
        self.press("Details")
        self.wait("Synopsis")
        self.rest(0.6)
        self.keep("details")
        self.press("Episodes")
        self.wait(FIRST_EPISODE)
        self.reach(LAST_EPISODE)
        self.rest(0.6)
        self.keep("last episode")

    def test_a_title_is_kept_in_my_lists(self):
        self.open_the_title()
        self.press("Save to My lists")
        self.wait("Remove from My lists")
        self.rest(0.5)
        self.keep("saved")
        self.press("Remove from My lists")
        self.wait("Save to My lists")

    def test_a_title_is_marked_as_watched(self):
        self.open_the_title()
        self.press("More actions")
        self.wait("Choose where details come from…")
        self.rest(0.6)
        self.keep("more actions")
        self.press("Mark as watched")
        self.wait("12 of 12 watched")
        self.rest(0.6)
        self.keep("watched")

    def test_a_held_card_shows_its_menu(self):
        self.start()
        self.wait("Glass Harbor", 40)
        self.rest(0.8)
        self.hold(CARD)
        self.wait("Save to My lists")
        self.rest(0.6)
        self.keep("held card")
        self.press("Save to My lists")
        self.wait_until_gone("Save to My lists")
        self.assertFalse(self.says("0 of 12 watched"), "holding opened the title")


class PageTest(FingerTest):
    def test_a_library_is_searched(self):
        self.start("--route", "library")
        self.wait("All titles", 40)
        self.write("orbit", "Search this library")
        self.wait_until_gone("Continue watching")
        self.keep("library search")
        self.press("Orbit of Ash")
        self.wait("0 of 12 watched")

    def test_every_tab_of_downloads_opens(self):
        self.start("--route", "downloads")
        self.wait("Nothing is downloading", 40)

        for tab, words in DOWNLOADS:
            self.press(tab)
            self.wait(words)
            self.rest(0.6)
            self.keep(f"downloads {tab}")

    def test_every_panel_of_home_opens(self):
        self.start()
        self.wait("Glass Harbor", 40)

        for panel, words in PANELS:
            self.open_the_menu_of_home()
            self.press(panel)
            self.wait(words)
            self.rest(0.8)
            self.keep(f"home menu {panel}")
            self.press("Close")
            self.wait_until_gone(words)

    def test_the_notifications_open_and_close(self):
        self.start()
        self.wait("Glass Harbor", 40)
        self.press("Notifications")
        self.wait("No notifications yet")
        self.rest(0.6)
        self.keep("notifications")
        self.press("Close notifications")
        self.wait_until_gone("No notifications yet")

    def test_a_light_theme_changes_every_page(self):
        def is_light():
            greys = self.look(self.page)

            return sum(greys) / len(greys) > LIGHT

        self.start("--route", "settings:look-and-feel")
        self.wait("Changes how the whole app looks.", 40)
        self.reach("Paper", across=0.7 if self.is_tablet else 0.5)
        self.assertFalse(is_light(), "the page was light before")
        self.press("Paper")
        self.until("a light page", is_light)
        self.rest(0.6)
        self.keep("paper settings")
        self.go_to("Libraries")
        self.wait("All titles")
        self.rest(0.8)
        self.keep("paper libraries")
        self.assertTrue(is_light(), "the libraries stay dark")


class SearchTest(StageTest):
    def test_a_film_is_found_with_a_filter(self):
        self.begin("Jellyfin")
        self.press("Search")
        self.press("Advanced search")
        self.until(
            "the page to search",
            lambda: self.shown("Back to Search" if self.is_laid else "Filters"),
        )
        self.rest(0.8)
        self.write("signal", "Any title")
        self.wait(FILM)
        self.rest(1)
        self.keep("search results")
        if self.is_laid:
            self.press_key(ENTER)
        else:
            self.press("Filters")
            self.wait("Close filters")
        self.wait_until_keyboard_leaves()
        self.press("Films")
        self.until("the chosen kind", lambda: any(thing.is_chosen for thing in self.shown("Films")))
        self.rest(0.6)
        self.keep("search filters")
        if not self.is_laid:
            self.press("Close filters")
            self.wait_until_gone("Close filters")
        self.rest(0.6)
        self.press(self.containing(FILM))
        self.wait("2024")
        self.until("the title page", lambda: self.shown("Resume"))
        self.rest(1)
        self.keep("found film")
        self.check_understood("jellyfin", "strangers")

    def test_a_pasted_link_opens_the_browser(self):
        self.begin()
        self.press("Search")
        self.write(LINK, "Search")
        self.wait("Open in browser")
        self.wait("Akaru can’t play web links on this device.")
        self.rest(1)
        self.keep("pasted link")
        self.press("Open in browser")
        self.until("the browser", lambda: not self.things, 20)
        self.rest(2)
        self.keep("browser with the link")
        self.come_back()
        self.until("Akaru again", lambda: self.things)
        self.check_understood("strangers")


class VisitTest(StageTest):
    @property
    def asked_again(self):
        return any(question["path"].endswith("/Resume") for question in self.heard("jellyfin"))

    def choose(self, kind):
        self.press_on_the_page(kind)
        self.until(kind, lambda: any(thing.is_chosen for thing in self.shown(kind)))

    def test_every_place_opens_with_every_service(self):
        self.begin("Jellyfin")
        self.install("Lantern Library", "lantern")
        self.install("Harbour Manga", "manga")
        self.install("Harbour Streams", "streams")
        self.connect_anilist()

        for place in PLACES:
            self.go_to(place)
            self.until(f"the page of {place}", lambda: self.is_at(place))
            self.rest(2)
            self.keep(f"visit {place}")
            self.assertFalse(self.says("Try again"), f"{place} failed")

        self.go_to("Novels")

        for tab, titles in NOVELS:
            self.press(tab)
            for title in titles:
                self.wait(title)
            self.rest(1)
            self.keep(f"visit {tab}")

        self.check_understood(
            "jellyfin", "anilist", "market", "novels", "pages", "dubs", "numbers", "strangers"
        )

    def press_card(self, name):
        def is_card(thing):
            return thing.is_button

        self.reach(name, is_card)
        self.press(name, is_card)

    def test_the_schedule_and_discover_lead_to_a_title(self):
        self.begin()
        self.connect_anilist()
        self.go_to("Home")
        self.wait("Connect a media server")
        self.rest(1.5)
        self.keep("home with anilist")
        self.go_to("Schedule")
        self.wait(RELATED)
        self.rest(1)
        self.keep("schedule of every anime")
        self.go_to("Discover")
        self.wait(RELATED)
        self.rest(1.5)
        self.keep("discover")
        self.choose("Manga")
        self.rest(1.5)
        self.keep("discover manga")
        self.choose("Anime")
        self.wait(RELATED)
        self.rest(1)
        self.press_card(self.containing(RELATED))
        self.wait("Episodes")
        self.rest(1)
        self.keep("title from discover")
        self.check_understood("anilist", "dubs", "popular", "strangers")

    def test_a_page_is_refreshed_by_pulling_it_down(self):
        self.begin("Jellyfin")
        self.rest(2)
        self.tell_stage("forget")
        if self.is_laid:
            self.press("More")
            self.press("Refresh this page")
            self.until("a new answer", lambda: self.asked_again)
            return

        self.drag(self.at(0.5, 0.3), down=70)
        self.rest(1.5)
        self.assertFalse(self.asked_again, "a short pull refreshed the page")
        self.tell_stage("slow/on")
        self.drag(self.at(0.5, 0.3), down=200)
        self.keep("refreshing")
        self.tell_stage("slow/off")
        self.until("a new answer", lambda: self.asked_again)
        self.rest(1.5)
        self.keep("refreshed")
        self.assertTrue(self.is_at("Home"))


class EpisodesTest(StageTest):
    def test_the_pause_screen_and_the_list_of_episodes(self):
        second = self.name_of(1)

        self.begin("Jellyfin")
        self.open_series()
        self.play(0)
        self.see_film()
        if not self.is_laid:
            self.turn(ON_ITS_SIDE)
            self.rest(1.2)
        self.pause()
        self.wait("Paused")
        self.rest(1)
        self.keep("pause screen")
        self.press_control("Episodes")
        self.until("the second episode", lambda: self.shown(second))
        self.rest(0.6)
        self.keep("episode list")
        self.press(second)
        self.wait_for_next(1)
        self.see_film()
        self.keep("second episode")
        self.leave_film()
        self.check_understood("jellyfin", "strangers")
