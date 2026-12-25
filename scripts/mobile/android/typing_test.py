import unittest
from itertools import zip_longest

from finger_test import FingerTest

WORDS = (
    ("orb", "it"),
    ("gla", "ss"),
    ("har", "bor"),
    ("lan", "tern"),
    ("pap", "er"),
    ("moo", "ns"),
    ("gar", "den"),
    ("sig", "nal"),
    ("lig", "hts"),
    ("sto", "rm"),
)
ROUNDS = 2
LEFT = 21
SETTINGS = "Search settings"
OUR_CLASS = "The keyboard writes through Akaru's copy of Slint's class"


class TypingTest(FingerTest):
    def read_the_keys(self):
        self.wait_for_keyboard()
        self.rest(1.5)
        self.keys = {name: frame.middle for name, frame in self.device.keys().items()}

    def open_search(self):
        self.start()
        self.wait("Glass Harbor", 60)
        self.press("Search")
        self.read_the_keys()

    def open_the_search_of_settings(self):
        self.start("--route", "settings")
        self.wait("Library and servers", 60)
        self.tap_field(SETTINGS)
        self.read_the_keys()

    def type_fast(self, letters):
        for letter in letters:
            self.tap(*self.keys[letter])

    def type_word(self, *parts):
        for part in parts:
            self.type_fast(part)
            self.rest(1.2)

    def words_in(self, name):
        field = self.field(name)

        return field.value.lower().split() if field else []

    def until_the_last_word_is(self, word, name="Search"):
        self.until(f"the word {word}", lambda: self.words_in(name)[-1:] == [word])

    def next_word(self):
        self.tap_out(" ")
        self.rest(0.5)

    def test_words_come_out_as_they_were_typed(self):
        self.open_search()
        self.assertIn(OUR_CLASS, self.device.shell("logcat -d -s Akaru"))

        for parts in WORDS * ROUNDS:
            self.type_word(*parts)
            self.next_word()
        self.rest(2)
        self.keep("twenty words")

        typed = ["".join(parts) for parts in WORDS * ROUNDS]
        written = self.words_in("Search")
        wrong = sum(word != wanted for word, wanted in zip_longest(written, typed))

        self.assertEqual(written, typed, f"{wrong} of {len(typed)} words are wrong")

    def test_a_letter_leaves_the_middle_of_a_word(self):
        self.open_the_search_of_settings()
        self.type_word("orb", "it")
        self.until_the_last_word_is("orbit", SETTINGS)
        for _ in range(2):
            self.press_key(LEFT)
            self.rest(0.5)
        self.tap(*self.keys["delete"])
        self.until("a word without its middle", lambda: self.holds_letters(SETTINGS, "orit"))
        self.rest(1)
        self.type_fast("b")
        self.until("the whole word", lambda: self.holds_letters(SETTINGS, "orbit"))
        self.rest(1)
        self.assertTrue(self.holds_letters(SETTINGS, "orbit"))

    def test_a_suggestion_takes_the_place_of_the_letters(self):
        self.open_search()
        self.type_word("har", "b")

        def suggestions():
            return [
                name for name in self.device.keys() if name.startswith("harb") and name != "harb"
            ]

        words = self.until("a suggestion", suggestions)
        self.keep("suggestions")
        self.tap(*self.device.keys()[words[0]].middle)
        self.until(
            f"the word {words[0]}",
            lambda: self.field("Search").value.lower().strip() == words[0],
        )
        self.rest(1)
        self.type_word("orb", "it")
        self.until_the_last_word_is("orbit")

    def test_a_cleared_field_stays_empty(self):
        self.open_the_search_of_settings()
        self.type_word("orb")
        self.type_fast("it")
        self.press("Clear search")
        self.until("an empty field", lambda: self.holds_letters(SETTINGS, ""))
        self.rest(1.5)
        self.assertTrue(self.holds_letters(SETTINGS, ""))
        self.tap_field(SETTINGS)
        self.rest(1)
        self.type_word("gla", "ss")
        self.until("only the new word", lambda: self.holds_letters(SETTINGS, "glass"))

    def test_a_password_keeps_every_letter(self):
        self.start("--route", "sign-in")
        self.wait("Jellyfin", 60)
        self.rest(1.5)
        self.press("Jellyfin")
        self.tap_field("Password")
        self.read_the_keys()
        self.type_fast("har")
        self.rest(1.2)
        self.type_fast("bor")
        self.until("six letters", lambda: self.is_as_long_as("harbor"))
        self.rest(1)
        self.tap(*self.keys["delete"])
        self.until("five letters", lambda: self.is_as_long_as("harbo"))
        self.keep("a password")

    def is_as_long_as(self, letters):
        field = self.field("Password")

        return field is not None and field.is_secret and len(field.value) == len(letters)

    def test_a_number_field_takes_digits(self):
        self.start()
        self.wait("Glass Harbor", 60)
        self.go_to("Downloads")
        self.press("Download settings")
        self.tap_field("Downloads at once")
        self.read_the_keys()

        before = self.field("Downloads at once").value

        self.type_fast("12")
        self.until("both digits", lambda: self.holds_letters("Downloads at once", f"{before}12"))
        self.rest(1)
        for _ in "12":
            self.tap(*self.keys["delete"])
        self.until("the old number", lambda: self.holds_letters("Downloads at once", before))
        self.keep("a number")


if __name__ == "__main__":
    unittest.main()
