from finger_test import ON_ITS_SIDE, UPRIGHT
from stage_test import StageTest

A_GLANCE = 4
LONGER_THAN_THE_DECODER_STAYS = 100
ANDROIDS_PICTURE_OF_THE_APP_IS_GONE = 3
LIT = 60
ALIKE = 4


class FilmTest(StageTest):
    def setUp(self):
        super().setUp()
        self.begin("Jellyfin")
        self.open_series()
        self.play(0)
        self.see_film()

    def pause_and_look(self):
        self.pause()
        self.rest(1)

        return self.look(self.film_place)

    def see_still_film(self):
        self.until("the picture", lambda: max(self.look(self.film_place)) > LIT, 20)

    def see_again(self, picture):
        def is_whole():
            return self.difference(picture, self.look(self.film_place)) < ALIKE

        self.until("the whole picture", is_whole, 20)

    def glance_away(self, seconds):
        self.leave_the_app()
        self.rest(seconds)
        self.come_back()
        self.rest(ANDROIDS_PICTURE_OF_THE_APP_IS_GONE)

    def test_a_paused_film_has_its_picture_after_a_glance_away(self):
        picture = self.pause_and_look()

        self.glance_away(A_GLANCE)
        self.see_again(picture)
        self.keep("after a glance")
        self.go_on()
        self.see_film()

    def test_a_paused_film_is_at_its_place_after_a_long_absence(self):
        picture = self.pause_and_look()

        self.show_controls()

        before = self.progress

        self.glance_away(LONGER_THAN_THE_DECODER_STAYS)
        self.see_again(picture)
        self.show_controls()
        self.keep("after a long absence")
        self.assertAlmostEqual(self.progress, before, delta=0.02)
        self.go_on()
        self.see_film()

    def test_a_paused_film_is_whole_after_every_turn(self):
        picture = self.pause_and_look()

        self.turn(ON_ITS_SIDE)
        self.see_still_film()
        self.rest(1)
        self.keep("paused on its side")
        self.turn(UPRIGHT)
        self.see_again(picture)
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
