import re
import time

from device import APP
from stage_test import StageTest

APP_NAME = "Akaru"
FOLLOWED = "Fixture Anime"
OFFER = "Get a notification for new episodes?"
PROMISE = "Akaru tells you when an episode is out"
REFUSAL = "Allow notifications for Akaru in the settings of this device"
REASON = "This device doesn’t allow them yet"
ALLOW, REFUSE = "Allow", "Don’t allow"
BOOT = "cat /proc/sys/kernel/random/boot_id"
PLANNING = 25
MINUTE = 60
UNTIL_THE_FIRST_AIRS = 10 * MINUTE
PAST_THE_WINDOW = 25 * MINUTE
PAST_A_KEPT_SCHEDULE = 4 * 60 * MINUTE


class RemindersTest(StageTest):
    def setUp(self):
        self.device.shell("settings put global auto_time 0")
        self.set_clock(0)
        super().setUp()

    def tearDown(self):
        self.device.shell("cmd statusbar collapse")
        self.set_clock(0)
        self.device.shell("settings put global auto_time 1")
        super().tearDown()

    def set_clock(self, ahead):
        self.device.shell(f"cmd alarm set-time {int((time.time() + ahead) * 1000)}")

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

    @property
    def alarms(self):
        waiting = self.device.shell("dumpsys alarm").partition("pending alarms:")[2]
        waiting = waiting.partition("Past-due")[0]

        return [
            alarm
            for alarm in re.split(r"(?=(?:RTC|ELAPSED)\w* \W\d+: )", waiting)
            if "EpisodeReminders" in alarm
        ]

    @property
    def planned(self):
        return max(re.findall(r"origWhen=(\S+ \S+)", "".join(self.alarms)), default="")

    @property
    def notices(self):
        words = self.device.shell("dumpsys notification --noredact")
        shown = words.partition("Notification List:")[2].partition("\n  \n")[0]

        return [
            notice
            for notice in re.split(r"(?=NotificationRecord\()", shown)
            if f"pkg={APP}" in notice and "channel=episodes" in notice
        ]

    @property
    def runs(self):
        return self.device.shell(f"pidof {APP} || true").strip()

    def follow_a_title(self):
        self.begin()
        self.connect_anilist()
        self.go_back()
        self.rest(0.6)
        self.go_to("Schedule")
        self.wait(OFFER)
        self.rest(1)
        self.keep("offer")

    def turn_on(self):
        self.follow_a_title()
        self.press("Turn on")
        self.answer(ALLOW)
        self.wait(PROMISE)
        self.until("the alarm", lambda: self.alarms, PLANNING)
        self.leave_the_app()
        self.rest(1)

    def let_it_air(self):
        self.assertEqual(self.notices, [])
        self.set_clock(PAST_THE_WINDOW)
        self.until("the notice", lambda: self.notices, 30)
        self.assertEqual(len(self.notices), 1)
        self.assertIn("Episode 2 is out", self.notices[0])
        self.device.shell("cmd statusbar expand-notifications")
        self.until("the open shade", lambda: self.frame_in("systemui", FOLLOWED))
        self.rest(1)
        self.keep("notice")

    def open_it(self):
        self.press_in("systemui", FOLLOWED)
        self.until("the title page", lambda: self.shows(" watched"), 40)
        self.rest(1.5)
        self.keep("title")
        self.assertEqual(self.notices, [])

    def test_an_episode_is_told_while_akaru_is_away(self):
        self.turn_on()
        self.let_it_air()
        self.open_it()
        self.go_back()
        self.until("the schedule", lambda: self.is_at("Schedule"))

    def test_an_episode_is_told_while_akaru_is_closed(self):
        self.turn_on()
        self.rest(6)
        self.device.shell(f"am kill {APP}")
        self.until("the end of Akaru", lambda: not self.runs)
        self.let_it_air()
        self.open_it()
        self.go_back()
        self.until("Home", lambda: self.is_at("Home"))
        self.go_back()
        self.rest(1.5)
        self.assertTrue(self.runs)

    def test_a_restart_keeps_the_plan(self):
        self.turn_on()
        self.restart()
        self.set_clock(0)
        self.until("the alarm after the restart", lambda: self.alarms, 60)
        self.let_it_air()

    def restart(self):
        port = f"tcp:{self.stage.rsplit(':')[-1]}"
        before = self.device.shell(BOOT)

        def is_up():
            try:
                return (
                    self.device.shell(BOOT) != before
                    and self.device.shell("getprop sys.boot_completed").strip() == "1"
                )
            except RuntimeError:
                return False

        self.device.close()
        self.device.adb("reboot")
        self.until("the restart", is_up, 90)
        self.device.open()
        self.device.adb("reverse", port, port)

    def test_a_changed_schedule_moves_the_reminder(self):
        self.set_clock(-PAST_A_KEPT_SCHEDULE)
        self.turn_on()

        self.set_clock(0)

        earliest = int(time.time()) + UNTIL_THE_FIRST_AIRS
        earliest = self.device.shell(f"date -d @{earliest} '+%F %T'").strip()

        self.assertLess(self.planned, earliest)
        self.come_back()
        self.until("the new time", lambda: self.planned >= earliest, 2 * PLANNING)

    def test_a_refusal_says_where_to_allow_them(self):
        self.follow_a_title()
        self.press("Turn on")
        self.answer(REFUSE)
        self.wait(REFUSAL)
        self.keep("refused")
        self.assertEqual(self.alarms, [])

        self.go_to("Settings")
        self.press("Accounts and sharing")
        self.wait(REASON)
        self.rest(1)
        self.keep("reason")
        self.press(f"{REASON}, Open settings")
        self.until("the settings of the device", lambda: self.frame_in("settings", APP_NAME))
        self.rest(1)
        self.keep("settings of the device")

        self.device.shell(f"pm grant {APP} android.permission.POST_NOTIFICATIONS")
        self.come_back()
        self.wait_until_gone(REASON)
        self.until("the alarm", lambda: self.alarms, PLANNING)
        self.rest(1)
        self.keep("allowed")
        self.press("New episodes")
        self.until("the end of the alarm", lambda: not self.alarms, PLANNING)

    def test_not_now_is_kept(self):
        self.follow_a_title()
        self.press("Not now")
        self.wait_until_gone(OFFER)
        self.go_to("Home")
        self.go_to("Schedule")
        self.rest(3)
        self.assertFalse(self.says(OFFER))
        self.assertEqual(self.alarms, [])
