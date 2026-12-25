import base64
import json

from device import APP
from finger_test import ON_ITS_SIDE, UPRIGHT
from stage_test import EPISODES, StageTest

OPEN_APPS = "KEYCODE_APP_SWITCH"
RULES = "akaru://auto-downloader"
RULES_PAGE = "Auto downloader"
BROKEN = "akaru://settings/../../etc/hosts"
REFUSAL = "This link leads to a page that doesn’t exist."
TURN_ON_FIRST = "Turn on Akaru Link first, then use the invite again."
NO_INVITE = "This invite doesn’t work. Create a new one."
ADDRESS = "Invite address"
CODE = "Pairing code"


def invite():
    made_up = {
        "id": [1] * 16,
        "address": {
            "id": "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c",
            "addrs": [],
        },
        "qr": [2] * 16,
    }
    words = json.dumps(made_up, separators=(",", ":")).encode()

    return "akaru-link:1:" + base64.urlsafe_b64encode(words).decode().rstrip("=")


class LinksTest(StageTest):
    def open_link(self, link):
        given = ",".join(["--silent", *self.arguments])

        self.device.shell(
            "am start -W -a android.intent.action.VIEW -c android.intent.category.BROWSABLE"
            f" -d '{link}' --esa arguments '{given}'"
        )

    def open_from_the_list_of_apps(self):
        width, height = (
            side * self.device.density for side in (self.screen.width, self.screen.height)
        )

        self.device.shell(f"input keyevent {OPEN_APPS}")
        self.rest(2)
        self.keep("list of apps")
        self.device.shell(f"input tap {width / 2:.0f} {height * 0.45:.0f}")
        self.until("Akaru", lambda: self.things, 40)

    @property
    def runs(self):
        return self.device.shell(f"pidof {APP} || true").strip()

    def end(self):
        self.leave_the_app()
        self.rest(6)
        self.device.shell(f"am kill {APP}")
        self.until("the end of Akaru", lambda: not self.runs)

    def check_that_it_stays_at(self, place):
        self.rest(2.5)
        self.assertTrue(self.is_at(place))

    def test_a_link_opens_the_running_app(self):
        self.begin("Jellyfin")
        self.open_series()
        before = self.runs

        self.open_link(RULES)
        self.until("the auto downloader", lambda: self.is_at(RULES_PAGE))
        self.rest(1)
        self.keep("over a title")
        self.go_back()
        self.wait(EPISODES[0])

        self.leave_the_app()
        self.rest(1.5)
        self.open_link(BROKEN)
        self.wait(REFUSAL)
        self.keep("broken")
        self.assertTrue(self.says(EPISODES[0]))

        self.leave_the_app()
        self.rest(1.5)
        self.open_link(RULES)
        self.until("the auto downloader again", lambda: self.is_at(RULES_PAGE))
        self.go_back()
        self.wait(EPISODES[0])
        self.assertEqual(self.runs, before)

    def test_a_link_opens_the_closed_app_once(self):
        self.begin()
        self.device.shell(f"am force-stop {APP}")
        self.until("the end of Akaru", lambda: not self.runs)

        self.open_link(RULES)
        self.until("the auto downloader", lambda: self.is_at(RULES_PAGE), 40)
        self.rest(1)
        self.keep("closed before")
        self.go_back()
        self.until("Home", lambda: self.is_at("Home"))

        self.turn(ON_ITS_SIDE)
        self.rest(1.5)
        self.turn(UPRIGHT)
        self.check_that_it_stays_at("Home")

        self.end()
        self.open_from_the_list_of_apps()
        self.until("Home again", lambda: self.is_at("Home"), 40)
        self.check_that_it_stays_at("Home")

        self.open_link(RULES)
        self.until("the auto downloader once more", lambda: self.is_at(RULES_PAGE))

    def test_an_invite_is_only_filled_in(self):
        link = f"akaru://link?invite={invite()}"

        self.begin()
        self.open_link(link)
        self.wait(TURN_ON_FIRST)
        self.rest(1)
        self.keep("invite while off")
        self.press("Use Akaru Link")
        self.wait("Paired devices")

        self.open_link(link)
        self.until("the invite", lambda: self.field(ADDRESS))
        self.check_the_invite("invite")

    def test_the_code_a_computer_shows_opens_akaru(self):
        self.begin()
        self.go_to("Settings")
        self.press("Accounts and sharing")
        self.press("Use Akaru Link")
        self.wait("Paired devices")
        self.device.shell(f"am force-stop {APP}")
        self.until("the end of Akaru", lambda: not self.runs)

        self.open_link(invite())
        self.until("the invite", lambda: self.field(ADDRESS), 40)
        self.check_the_invite("scanned")

        self.open_link("akaru-link:1:nothing")
        self.wait(NO_INVITE)
        self.check_the_invite("not an invite")

    def check_the_invite(self, name):
        self.rest(3)
        self.keep(name)
        self.assertEqual(self.field(ADDRESS).value, invite())
        self.assertIsNone(self.field(CODE))
        self.assertTrue(self.shown("Continue"))
        self.assertFalse(self.shown("Confirm device"))
