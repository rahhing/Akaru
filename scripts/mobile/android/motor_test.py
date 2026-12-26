import re

from device import APP
from stage_test import StageTest

FIRM, STEP = 0, 4
CARD = "Lanterns at Low Tide"
SETTING = "haptic_feedback_enabled"
LISTS_WHAT_THE_MOTOR_DID = 31


class MotorTest(StageTest):
    def setUp(self):
        if self.version < LISTS_WHAT_THE_MOTOR_DID:
            self.skipTest("this Android doesn’t say what its motor did")

        self.let_the_motor(True)
        super().setUp()

    def tearDown(self):
        self.let_the_motor(True)
        super().tearDown()

    def let_the_motor(self, move):
        self.device.shell(f"settings put system {SETTING} {int(move)}")

    @property
    def moves(self):
        words = self.device.shell("dumpsys vibrator_manager").partition("Recent vibrations:")[2]
        lines = words.partition("Aggregated")[0].splitlines()

        return [
            (line.split("|")[0].strip(), int(re.search(r"constant=(\d+)", line)[1]))
            for line in lines
            if f"| {APP} " in line and "constant=" in line and "ignored" not in line
        ]

    def felt(self, act):
        before = self.moves

        act()
        self.rest(1.2)

        return [kind for time, kind in self.moves if (time, kind) not in before]

    def turn_akaru_link(self):
        self.press("Use Akaru Link")

    def test_a_finger_is_answered_once(self):
        self.begin()
        self.go_to("Discover")
        self.wait("Trending now")
        self.rest(1)

        card = self.spot(self.reach(CARD))

        self.assertEqual(self.felt(lambda: self.drag(card, across=-90)), [])
        self.assertEqual(self.felt(lambda: self.device.touch([[0, *card], [800, *card]])), [FIRM])
        self.keep("held card")
        self.assertEqual(self.felt(self.go_back), [])
        self.assertEqual(self.felt(lambda: self.tap(*card)), [])
        self.until("the title page", lambda: self.shows(" watched"))
        self.assertEqual(self.felt(self.go_back), [])
        if not self.is_laid:
            self.see_a_pull_answered()

    def see_a_pull_answered(self):
        for _ in range(3):
            self.drag(self.at(0.5, 0.3), down=self.screen.height * 0.3)
        self.rest(1)

        pull = self.felt(lambda: self.drag(self.at(0.5, 0.25), down=self.screen.height * 0.45))

        self.assertEqual(pull, [FIRM])

    def test_a_switch_is_felt_unless_the_device_says_no(self):
        self.begin()
        self.go_to("Settings")
        self.press("Accounts and sharing")
        self.wait("Use Akaru Link")
        self.rest(0.6)
        self.assertEqual(self.felt(self.turn_akaru_link), [STEP])
        self.let_the_motor(False)
        self.assertEqual(self.felt(self.turn_akaru_link), [])

    def test_a_film_moves_nothing_and_its_chapters_do(self):
        self.begin("Jellyfin")
        self.open_series()

        before = self.moves

        self.play(0)
        self.wait_for_film(after=0.5, limit=100)
        self.assertEqual(self.moves, before)
        self.pause()

        chapters = self.felt(lambda: self.seek(0.02))

        self.assertTrue(chapters)
        self.assertEqual(set(chapters), {STEP})
