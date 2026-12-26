import re
import time
from dataclasses import dataclass

from device import APP, SLEEP, WAKE
from flows_test import BOOK, LINES, epub
from stage_test import ASKS_ABOUT_NOTIFICATIONS, EPISODES, StageTest

ALBUM = "Low Orbit"
SONGS = "Signal at Dusk", "The Last Frequency"
LIBRARY = "Lantern Library"
CHAPTERS = "The compass", "Across the bay"
CALLER = "5550100"
OPEN_APPS = "KEYCODE_APP_SWITCH"
PAUSED, PLAYING = 2, 3
PLAYBACK, DOWNLOADS = "PlaybackService", "DownloadService"
ALLOWED, REFUSED = "Allow", "Don"
QUESTIONS, SYSTEM = "permission", "com.android.systemui"
MOBILE_DATA = "Download over mobile data?"
WAITING, WIFI_IS_BACK = "Waiting for Wi-Fi", "Wi-Fi is back. Open Akaru to go on"
CUT_OFF, RESTING = "Waiting for a connection", "Waiting to try again"
ONE_MORE = "1 more"
SPEECH = 420
LEAVES = 12
DRAWN_FOR_NOBODY = "took the window while it was drawn"
KEYS_GO_TO_THE_SESSION = 31
LOOKS_FOR_WIFI_WHEN_TOLD = 30


@dataclass(frozen=True)
class Sound:
    title: str
    words: str
    state: int
    seconds: float
    active: bool


class BackgroundTest(StageTest):
    def setUp(self):
        self.device.shell("locksettings set-disabled false")
        self.wake()
        super().setUp()

    def start(self, *more):
        self.device.start([*self.arguments, *more])
        self.screen = self.device.screen

    def wait_until_keyboard_leaves(self):
        super().wait_until_keyboard_leaves()
        self.rest(0.8)

    def tearDown(self):
        self.device.adb("emu", "gsm", "cancel", CALLER)
        self.device.shell("dumpsys deviceidle unforce; dumpsys battery reset")
        self.wake()
        super().tearDown()

    def lock(self):
        self.device.shell(f"input keyevent {SLEEP}")

    def wake(self):
        self.device.shell(f"input keyevent {WAKE}; wm dismiss-keyguard; cmd statusbar collapse")

    def swipe_akaru_away(self):
        width, height = (side * self.device.density for side in (self.screen.width, self.screen.height))

        def is_gone():
            self.leave_the_app()
            self.rest(1.5)
            self.device.shell(f"input keyevent {OPEN_APPS}")
            self.rest(2)
            self.keep("open apps")
            self.device.shell(
                f"input swipe {width / 2:.0f} {height * 0.5:.0f} {width / 2:.0f} {height * 0.05:.0f} 120"
            )
            self.rest(2)

            return not self.is_running

        self.until("the ended app", is_gone, 30)

    @property
    def is_running(self):
        return bool(self.device.shell(f"pidof {APP} || true").strip())

    @property
    def last_words(self):
        ended = self.device.shell(f"dumpsys activity exit-info {APP} | head -30")
        said = self.device.shell("logcat -d -v brief RustStdoutStderr:V '*:S' | tail -30")

        return f"{ended}\n{said}"

    def key(self, name):
        keys = "cmd media_session" if self.version >= KEYS_GO_TO_THE_SESSION else "media"

        self.device.shell(f"{keys} dispatch {name}")

    @property
    def sound(self):
        words = self.device.shell("dumpsys media_session")
        ours = re.search(rf"package={re.escape(APP)}\n.*?metadata:[^\n]*", words, re.DOTALL)

        if not ours:
            return None

        state = re.search(r"state=PlaybackState \{state=(?:\w+\()?(\d+)\)?, position=(\d+)", ours[0])
        words = re.search(r"description=([^\n]*)", ours[0])

        return Sound(
            words[1].partition(",")[0] if words else "",
            words[1] if words else "",
            int(state[1]) if state else 0,
            int(state[2]) / 1000 if state else 0,
            "active=true" in ours[0],
        )

    def is_sound(self, state, title=None):
        sound = self.sound

        return bool(sound) and sound.state == state and title in (None, sound.title)

    def is_about(self, words):
        sound = self.sound

        return bool(sound) and words in sound.words

    def wait_for_sound(self, state, title=None, seconds=20):
        name = "playing" if state == PLAYING else "paused"

        self.until(f"{title or 'the sound'} {name}", lambda: self.is_sound(state, title), seconds)

    def holds(self, service):
        words = self.device.shell(f"dumpsys activity services {APP}")
        ours = re.search(rf"ServiceRecord\{{[^\n]*\.{service}[^\n]*\n.*?(?=ServiceRecord|\Z)", words, re.DOTALL)

        return bool(ours) and "isForeground=true" in ours[0]

    @property
    def locks(self):
        power = self.device.shell("dumpsys power")
        held = power.partition("Wake Locks:")[2].partition("\n\n")[0]
        wifi = self.device.shell("dumpsys wifi | grep '^ *WifiLock{' || true")

        return sorted(set(re.findall(r"akaru:\w+", held + wifi)))

    @property
    def notices(self):
        words = self.device.shell("dumpsys notification --noredact")
        shown = words.partition("Notification List:")[2].partition("\n  \n")[0]
        ours = re.split(r"(?=NotificationRecord\()", shown)

        return [notice for notice in ours if f"pkg={APP}" in notice]

    def notice_says(self, words):
        return any(words in notice for notice in self.notices)

    def button_elsewhere(self, package, name):
        return next(
            (
                thing["frame"]
                for thing in self.device.ask(do="look")["things"]
                if package in thing["package"]
                and thing["kind"].endswith("Button")
                and (thing["name"] or thing["value"]).startswith(name)
            ),
            None,
        )

    def press_elsewhere(self, package, name):
        x, y, width, height = self.until(
            f"the button {name}", lambda: self.button_elsewhere(package, name)
        )

        self.keep(f"button {name}")
        self.device.shell(f"input tap {x + width / 2:.0f} {y + height / 2:.0f}")

    def answer_the_question(self, answer):
        if self.version < ASKS_ABOUT_NOTIFICATIONS:
            return

        self.press_elsewhere(QUESTIONS, answer)
        self.until("the answer", lambda: not self.button_elsewhere(QUESTIONS, answer))

    def place_of_the_notification(self, words):
        return next(
            (
                thing["frame"]
                for thing in self.device.ask(do="look")["things"]
                if SYSTEM in thing["package"] and words in thing["name"] + thing["value"]
            ),
            None,
        )

    def open_the_notification(self, words):
        def is_there():
            self.device.shell("cmd statusbar expand-notifications")
            self.rest(1.5)
            return self.place_of_the_notification(words)

        return self.until(f"the notification {words}", is_there)

    def press_in_the_notification(self, name, words):
        x, y, _, height = self.open_the_notification(words)

        if not self.button_elsewhere(SYSTEM, name):
            self.device.shell(
                f"input swipe {x + 40:.0f} {y + height / 2:.0f} {x + 40:.0f} {y + height / 2 + 500:.0f} 300"
            )
            self.rest(1)
        self.press_elsewhere(SYSTEM, name)
        self.rest(1)
        self.device.shell("cmd statusbar collapse")

    def play_the_album(self):
        self.begin("Jellyfin")
        self.go_to("Music")
        self.press("Albums")
        self.rest(1)
        self.press(self.until("the album", self.find_album))
        self.wait(SONGS[1])
        self.rest(1)
        self.press("Play")
        self.wait_for_sound(PLAYING, SONGS[0])

    def find_album(self):
        return next(
            (thing.name for thing in self.things if thing.is_button and thing.name.startswith(ALBUM)),
            None,
        )

    def check_that_sound_moves(self, seconds):
        self.key("pause")
        self.wait_for_sound(PAUSED)

        before = self.sound

        self.key("play")
        self.wait_for_sound(PLAYING)
        self.rest(seconds)
        self.key("pause")
        self.wait_for_sound(PAUSED)

        after = self.sound

        self.key("play")
        self.wait_for_sound(PLAYING)
        self.assertEqual(after.title, before.title)
        self.assertGreater(after.seconds - before.seconds, seconds * 0.7)

    def check_that_nothing_is_held(self):
        self.until("the end of every lock", lambda: not self.locks)
        self.assertFalse(self.holds(PLAYBACK))
        self.assertFalse(self.holds(DOWNLOADS))
        self.assertEqual(self.notices, [])

    def begin_a_slow_download(self, answer):
        self.begin("Jellyfin")
        self.open_series()
        self.tell_stage("slow/on")
        self.rest(1)
        self.download(0)
        self.answer_the_question(answer)

    def download(self, episode):
        self.choose_to_download(episode)

        if self.says(MOBILE_DATA):
            self.assertIsNone(self.button_elsewhere(QUESTIONS, ALLOWED))
            self.keep("mobile data")
            self.press("Use mobile data")
            self.rest(1)

    def choose_to_download(self, episode):
        row = self.reach(f"Play {self.name_of(episode)}").frame

        self.press("Download episode", lambda thing: row.holds(thing.frame.middle))
        self.rest(1)

    @property
    def deep_sleep(self):
        return self.device.shell("dumpsys deviceidle get deep").strip()

    def fall_into_deep_sleep(self):
        self.device.shell("dumpsys battery unplug")
        self.until("a phone without a charger", lambda: self.charger == "false", 10)

        if self.device.shell("dumpsys deviceidle enabled deep").strip() == "0":
            self.addCleanup(self.device.shell, "dumpsys deviceidle disable deep")
            self.device.shell("dumpsys deviceidle enable deep")

        self.until("the deep sleep", self.is_forced_to_sleep, 10)

    def is_forced_to_sleep(self):
        self.device.shell("dumpsys deviceidle force-idle deep || true")

        return self.deep_sleep == "IDLE"

    @property
    def charger(self):
        return self.device.shell("dumpsys deviceidle get charging").strip()

    def wait_for_downloads(self, count):
        self.until("the finished downloads", lambda: self.finished_downloads() == count, 100)
        self.until("the end of the service", lambda: not self.holds(DOWNLOADS))
        self.check_that_nothing_is_held()

    def finished_downloads(self):
        words = self.device.shell(
            f"su 0 find /data/data/{APP}/files/downloads -type f -name '*.mkv' 2>/dev/null || true"
        )

        return len(words.splitlines())


class MusicTest(BackgroundTest):
    def test_an_album_goes_on_behind_the_lock(self):
        self.play_the_album()
        self.leave_the_app()
        self.until("the service", lambda: self.holds(PLAYBACK))
        self.lock()
        self.rest(1)
        self.assertEqual(self.locks, ["akaru:playback"])
        self.check_that_sound_moves(6)
        self.key("next")
        self.wait_for_sound(PLAYING, SONGS[1])
        self.key("previous")
        self.wait_for_sound(PLAYING, SONGS[0])
        self.device.shell(f"input keyevent {WAKE}")
        self.rest(1.5)
        self.keep("lock screen")
        self.wake()
        self.device.shell("cmd statusbar expand-notifications")
        self.rest(1.5)
        self.keep("notification")
        self.device.shell("cmd statusbar collapse")
        self.key("pause")
        self.wait_for_sound(PAUSED)
        self.until("the end of the lock", lambda: not self.locks, 30)
        self.assertTrue(self.holds(PLAYBACK))

    def test_a_call_pauses_the_song_until_it_ends(self):
        self.play_the_album()
        self.leave_the_app()
        self.device.adb("emu", "gsm", "call", CALLER)
        self.wait_for_sound(PAUSED)
        self.keep("call")
        self.device.adb("emu", "gsm", "accept", CALLER)
        self.rest(3)
        self.assertTrue(self.is_sound(PAUSED))
        self.device.adb("emu", "gsm", "cancel", CALLER)
        self.wait_for_sound(PLAYING, SONGS[0])

    def test_pulled_out_headphones_pause_the_song(self):
        self.play_the_album()
        self.leave_the_app()
        self.device.shell("su 0 am broadcast -a android.media.AUDIO_BECOMING_NOISY")
        self.wait_for_sound(PAUSED)
        self.rest(2)
        self.assertTrue(self.is_sound(PAUSED))

    def test_swiping_akaru_away_ends_the_song(self):
        self.play_the_album()
        self.leave_the_app()
        self.until("the service", lambda: self.holds(PLAYBACK))
        self.swipe_akaru_away()
        self.assertIsNone(self.sound)
        self.check_that_nothing_is_held()

    def allow_the_small_window(self, answer):
        self.device.shell(f"cmd appops set {APP} PICTURE_IN_PICTURE {answer}")

    def test_a_video_without_the_small_window_pauses_when_akaru_is_left(self):
        self.addCleanup(self.allow_the_small_window, "default")
        self.begin("Jellyfin")
        self.allow_the_small_window("ignore")
        self.open_series()
        self.reach(f"Play {self.name_of(0)}")
        self.press(f"Play {self.name_of(0)}")
        self.wait_for_sound(PLAYING, EPISODES[0])
        self.wait_for_film(after=0.03)
        self.leave_the_app()
        self.wait_for_sound(PAUSED)
        self.rest(1)
        self.assertGreater(self.sound.seconds, 2)
        self.assertFalse(self.sound.active)
        self.check_that_nothing_is_held()


class ReadAloudTest(BackgroundTest):
    def listen(self):
        self.wait("Reader settings")
        self.rest(1)
        self.press("Read aloud")
        self.until(
            "the device or a choice",
            lambda: self.says("Stop reading aloud") or self.says("Choose a model"),
        )
        self.rest(0.8)
        if self.says("Choose a model"):
            self.press("Kokoro 82M")
            self.rest(0.5)
            self.press("Download")
            self.until("the voice", lambda: self.says("Choose a voice"), 120)
            self.press("Heart, English · American · Female")
            self.rest(0.6)
            self.press("Start listening")
            self.wait("Stop reading aloud", 60)
        elif self.says("Play"):
            self.press("Play")
        self.wait_for_sound(PLAYING, seconds=60)

    def test_a_novel_goes_on_with_its_next_chapter_behind_the_lock(self):
        self.begin()
        self.install(LIBRARY, "lantern")
        self.go_to("Novels")
        self.press("Web novels")
        self.rest(1)
        self.press("Details")
        self.press("Read")
        self.press("Start reading")
        self.listen()
        self.assertTrue(self.is_about(CHAPTERS[0]))
        self.leave_the_app()
        self.lock()
        self.until("the next chapter", lambda: self.is_about(CHAPTERS[1]), SPEECH)
        self.wait_for_sound(PLAYING)
        self.assertTrue(self.holds(PLAYBACK))
        self.assertEqual(self.locks, ["akaru:playback"])

    def test_read_aloud_goes_on_behind_the_lock(self):
        self.share(f"{BOOK}.epub", epub())
        self.begin()
        self.go_to("Manga")
        self.press("Books")
        self.press(BOOK)
        self.listen()
        self.leave_the_app()
        self.until("the service", lambda: self.holds(PLAYBACK))
        self.lock()
        self.rest(6)
        self.assertTrue(self.is_sound(PLAYING))
        self.assertEqual(self.locks, ["akaru:playback"])
        self.key("pause")
        self.wait_for_sound(PAUSED)
        self.key("play")
        self.wait_for_sound(PLAYING)
        self.until(f"the end of {len(LINES)} lines", lambda: not self.is_sound(PLAYING), SPEECH)
        self.until("the end of the service", lambda: not self.holds(PLAYBACK), 60)
        self.check_that_nothing_is_held()


class DownloadTest(BackgroundTest):
    def test_downloads_go_on_in_a_sleeping_phone(self):
        self.begin_a_slow_download(ALLOWED)
        self.download(1)
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.until("the notification", lambda: self.notice_says(EPISODES[0]))
        self.until("the second download", lambda: self.notice_says(ONE_MORE))
        self.device.shell("cmd statusbar expand-notifications")
        self.rest(1.5)
        self.keep("notification")
        self.device.shell("cmd statusbar collapse")
        self.lock()
        self.fall_into_deep_sleep()
        self.assertEqual(self.locks, ["akaru:downloads"])
        self.assertEqual(self.finished_downloads(), 0)
        self.wait_for_downloads(2)
        self.assertEqual(self.deep_sleep, "IDLE")

    def test_downloads_need_no_notifications(self):
        self.skip_without_a_question()
        self.begin_a_slow_download(REFUSED)
        self.download(1)
        self.assertIsNone(self.button_elsewhere(QUESTIONS, ALLOWED))
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.wait_for_downloads(2)

    def test_the_notification_pauses_and_resumes(self):
        self.begin_a_slow_download(ALLOWED)
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.press_in_the_notification("Pause", EPISODES[0])
        self.until("the end of the service", lambda: not self.holds(DOWNLOADS))
        self.until("the end of every lock", lambda: not self.locks)
        self.assertTrue(self.notice_says("Paused"))
        self.rest(35)
        self.assertEqual(self.finished_downloads(), 0)
        self.press_in_the_notification("Resume", "Paused")
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.wait_for_downloads(1)

    def test_a_download_swiped_away_goes_on_at_the_next_start(self):
        self.begin_a_slow_download(ALLOWED)
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.swipe_akaru_away()
        self.check_that_nothing_is_held()
        self.assertEqual(self.finished_downloads(), 0)
        self.start()
        self.wait_for_downloads(1)

    def kill_during_a_download(self):
        self.begin_a_slow_download(ALLOWED)
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.rest(5)
        self.device.shell(f"su 0 kill -9 $(pidof {APP})")
        self.until("the ended app", lambda: not self.is_running)
        self.assertEqual(self.finished_downloads(), 0)
        self.start()

    def test_a_killed_download_goes_on_at_the_next_start(self):
        self.kill_during_a_download()
        self.until("the bar of Home", lambda: self.is_at("Home"), 40)
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.leave_the_app()
        self.wait_for_downloads(1)

    def test_a_killed_download_goes_on_when_akaru_is_left_at_once(self):
        self.kill_during_a_download()
        self.leave_the_app()
        self.wait_for_downloads(1)


class WifiTest(BackgroundTest):
    def setUp(self):
        super().setUp()
        self.device.shell("svc wifi disable")
        self.until("no Wi-Fi", lambda: not self.has_wifi)
        self.join_the_wifi()

    def tearDown(self):
        self.fly(False)
        self.forget_the_wifi()
        super().tearDown()

    @property
    def is_awake(self):
        return "mWakefulness=Awake" in self.device.shell("dumpsys power")

    def join_the_wifi(self):
        if self.version >= LOOKS_FOR_WIFI_WHEN_TOLD or self.is_awake:
            super().join_the_wifi()
            return

        self.device.shell(f"input keyevent {WAKE}")
        super().join_the_wifi()
        self.lock()

    @property
    def has_job(self):
        jobs = self.device.shell(f"dumpsys jobscheduler {APP}")

        return bool(re.search(rf"JOB \S+/1: [^\n]*{re.escape(APP)}", jobs))

    def lose_the_wifi_for_long(self):
        self.begin_a_slow_download(ALLOWED)
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.lock()
        self.device.shell("svc wifi disable")
        self.until("the words of the waiting", lambda: self.notice_says(WAITING), 30)
        self.assertFalse(self.has_job)
        self.until("the end of the service", lambda: not self.holds(DOWNLOADS), 90)
        self.until("the end of every lock", lambda: not self.locks)
        self.until("the job", lambda: self.has_job)
        self.until("the words without a service", lambda: self.notice_says(WAITING), 5)
        self.rest(25)
        self.assertTrue(self.notice_says(WAITING))
        self.assertEqual(self.finished_downloads(), 0)

    def test_a_download_that_never_began_starts_by_itself_on_wifi(self):
        self.device.shell("svc wifi disable")
        self.until("no Wi-Fi", lambda: not self.has_wifi)
        self.begin("Jellyfin")
        self.open_series()
        self.choose_to_download(0)
        self.wait(MOBILE_DATA)
        self.press("Wait for Wi-Fi")
        self.rest(1)
        self.leave_the_app()
        self.lock()
        self.until("the job", lambda: self.has_job)
        self.assertEqual(self.notices, [])
        self.assertEqual(self.locks, [])
        self.assertEqual(self.finished_downloads(), 0)
        self.join_the_wifi()
        self.until("the finished download", lambda: self.finished_downloads() == 1, 100)
        self.until("the end of the job", lambda: not self.has_job)
        self.check_that_nothing_is_held()

    def test_a_download_outlasts_the_flight_mode(self):
        self.begin_a_slow_download(ALLOWED)
        self.leave_the_app()
        self.until("the service", lambda: self.holds(DOWNLOADS))
        self.lock()
        self.fly(True)
        self.device.shell("svc wifi disable")
        self.until("the words of the waiting", lambda: self.notice_says(CUT_OFF), 30)
        self.until("the end of the service", lambda: not self.holds(DOWNLOADS), 90)
        self.until("the end of every lock", lambda: not self.locks)
        self.until("the job", lambda: self.has_job)
        self.until("the words without a service", lambda: self.notice_says(CUT_OFF), 5)
        self.rest(5)
        self.assertTrue(self.notice_says(CUT_OFF))
        self.assertEqual(self.finished_downloads(), 0)
        self.fly(False)
        self.join_the_wifi()
        self.until("the finished download", lambda: self.finished_downloads() == 1, 160)
        self.until("the end of the job", lambda: not self.has_job)
        self.check_that_nothing_is_held()

    def fly(self, flies):
        self.device.shell(f"cmd connectivity airplane-mode {'enable' if flies else 'disable'}")

    def test_a_download_goes_on_by_itself_when_the_wifi_is_back(self):
        self.lose_the_wifi_for_long()
        self.join_the_wifi()
        self.until("the progress", lambda: self.notices and not self.notice_says(WAITING), 30)
        self.assertFalse(self.holds(DOWNLOADS))
        self.assertEqual(self.locks, [])
        self.until("the finished download", lambda: self.finished_downloads() == 1, 100)
        self.until("the end of the job", lambda: not self.has_job)
        self.check_that_nothing_is_held()

    def test_an_ended_akaru_asks_to_be_opened_when_the_wifi_is_back(self):
        self.lose_the_wifi_for_long()
        self.device.shell(f"am kill {APP}")
        self.until("the ended app", lambda: not self.is_running)
        self.join_the_wifi()
        self.until("the question", lambda: self.notice_says(WIFI_IS_BACK), 30)
        self.assertEqual(self.finished_downloads(), 0)
        self.wake()

        x, y, width, height = self.open_the_notification(WIFI_IS_BACK)

        self.keep("wifi is back")
        self.device.shell(f"input tap {x + width / 2:.0f} {y + height / 2:.0f}")
        self.until("the page Downloads", lambda: self.is_at("Downloads"), 40)
        self.start()
        self.wait_for_downloads(1)

    def test_a_refused_download_lets_the_phone_sleep_until_its_next_try(self):
        self.begin_a_slow_download(ALLOWED)
        self.tell_stage("busy/100")
        self.download(1)
        self.leave_the_app()
        self.lock()
        self.until("the first download", lambda: self.finished_downloads() == 1, 60)
        self.until("the words of the waiting", lambda: self.notice_says(RESTING))
        self.check_that_a_job_waits()
        self.tell_stage("busy/0")
        self.rest(10)
        self.check_that_a_job_waits()
        self.until("the second download", lambda: self.finished_downloads() == 2, 300)
        self.until("the end of the job", lambda: not self.has_job)
        self.check_that_nothing_is_held()

    def check_that_a_job_waits(self):
        self.assertFalse(self.holds(DOWNLOADS))
        self.assertEqual(self.locks, [])
        self.assertTrue(self.has_job)
        self.assertEqual(self.finished_downloads(), 1)

    def test_stop_ends_the_waiting_for_the_wifi(self):
        self.lose_the_wifi_for_long()
        self.wake()
        self.press_in_the_notification("Stop", WAITING)
        self.until("the end of the job", lambda: not self.has_job)
        self.until("the end of the notification", lambda: not self.notices)
        self.lock()
        self.join_the_wifi()
        self.rest(20)
        self.assertEqual(self.finished_downloads(), 0)
        self.check_that_nothing_is_held()


class RestTest(BackgroundTest):
    def test_nothing_is_drawn_after_akaru_is_left(self):
        self.begin_a_slow_download(ALLOWED)
        for episode in range(1, len(EPISODES)):
            self.download(episode)

        for _ in range(LEAVES):
            self.leave_the_app()
            self.rest(1.2)

            left = self.device.shell("date '+%m-%d %H:%M:%S.000'").strip()

            self.rest(2.5)

            said = self.device.shell(f"logcat -b main -d -v brief -T '{left}'")

            self.assertNotIn(DRAWN_FOR_NOBODY, said)
            if not self.is_running:
                self.fail(f"Akaru is gone:\n{self.last_words}")
            self.come_back()
            self.rest(0.8)

    def test_akaru_is_quiet_after_it_is_left(self):
        self.begin("Jellyfin")
        self.rest(2)
        self.leave_the_app()
        self.rest(5)

        before = self.ticks()
        began = time.monotonic()

        self.rest(20)

        share = (self.ticks() - before) / (time.monotonic() - began)

        self.assertLess(share, 1, "hundredths of a second of work in each second")
        self.check_that_nothing_is_held()

    def ticks(self):
        pid = self.device.shell(f"pidof {APP}").strip()
        fields = self.device.shell(f"cat /proc/{pid}/stat").rpartition(")")[2].split()

        return int(fields[11]) + int(fields[12])
