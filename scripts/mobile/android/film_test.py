from finger_test import ON_ITS_SIDE, UPRIGHT
from stage_test import StageTest

A_GLANCE = 4
LONGER_THAN_THE_DECODER_STAYS = 100
LIT = 60
ALIKE = 4


class FilmTest(StageTest):
    def setUp(self):
        super().setUp()
        self.begin("Jellyfin")
        self.open_series()
        self.play(0)
        self.see_film()

    def see_still_film(self):
        self.until("the picture", lambda: max(self.look(self.film_place)) > LIT, 20)

    def glance_away(self, seconds):
        self.leave_the_app()
        self.rest(seconds)
        self.come_back()

    def test_a_paused_film_has_its_picture_after_a_glance_away(self):
        self.pause()
        self.glance_away(A_GLANCE)
        self.see_still_film()
        self.keep("after a glance")
        self.go_on()
        self.see_film()

    def test_a_paused_film_is_at_its_place_after_a_long_absence(self):
        self.pause()

        before = self.progress

        self.glance_away(LONGER_THAN_THE_DECODER_STAYS)
        self.see_still_film()
        self.show_controls()
        self.keep("after a long absence")
        self.assertAlmostEqual(self.progress, before, delta=0.02)
        self.go_on()
        self.see_film()

    def test_a_paused_film_is_whole_after_every_turn(self):
        self.pause()
        self.rest(1)

        before = self.look(self.film_place)

        def is_whole():
            return self.difference(before, self.look(self.film_place)) < ALIKE

        self.turn(ON_ITS_SIDE)
        self.see_still_film()
        self.rest(1)
        self.keep("paused on its side")
        self.turn(UPRIGHT)
        self.until("the whole picture", is_whole)
        self.keep("paused upright")

    def test_the_next_film_begins_on_a_new_surface(self):
        self.press_control("Next episode")
        self.wait_for_next(1)
        self.see_film()
        self.keep("next episode")
        self.leave_film()
        self.play(2)
        self.see_film()
        self.keep("another episode")
