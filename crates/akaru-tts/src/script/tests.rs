use super::{Correction, Language, Script};

fn spoken(source: &str) -> String {
    Script::new(source, &[]).text().to_owned()
}

fn check(cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_eq!(spoken(source), *expected, "{source}");
    }
}

#[test]
fn numbers_dates_times_money_and_units_become_words() {
    check(&[
        (
            "The bridge was built in 1847 and rebuilt in 1905.",
            "The bridge was built in eighteen forty seven and rebuilt in nineteen oh five.",
        ),
        (
            "He paid 1,250 gold coins for 3.5 kg of salt.",
            "He paid one thousand two hundred fifty gold coins for three point five kilograms of salt.",
        ),
        (
            "Moved to 7:30 p.m. on March 3rd, 2021.",
            "Moved to seven thirty P M on March third, twenty twenty one.",
        ),
        (
            "It was -12°C outside, 40 km away.",
            "It was minus twelve degrees Celsius outside, forty kilometers away.",
        ),
        ("She won 2-1.", "She won two to one."),
        ("About 66% of it.", "About sixty six percent of it."),
        (
            "It cost $45 a night.",
            "It cost forty five dollars a night.",
        ),
        ("At 9:05 he left.", "At nine oh five he left."),
        ("We meet at 6 a.m.", "We meet at six A M."),
        (
            "Add 1/2 a cup, then 3/4.",
            "Add one half a cup, then three quarters.",
        ),
        (
            "There were 2000 soldiers.",
            "There were two thousand soldiers.",
        ),
        ("The 90s were loud.", "The nineties were loud."),
        ("Room No. 9 and #4.", "Room number nine and number four."),
    ]);
}

#[test]
fn headings_and_roman_numerals_are_read_as_numbers() {
    check(&[
        (
            "Chapter 12: The Long Way Home",
            "Chapter twelve: The Long Way Home.",
        ),
        ("Part IV", "Part four."),
        ("Chapter XIV – Ashes", "Chapter fourteen. Ashes."),
        (
            "King Henry VIII never slept.",
            "King Henry the eighth never slept.",
        ),
        ("World War II ended.", "World War two ended."),
        ("I saw him. I ran.", "I saw him. I ran."),
    ]);
}

#[test]
fn abbreviations_and_initials_lose_their_dots_but_keep_the_sentence_end() {
    check(&[
        (
            "Dr. Hale and Mrs. Finch arrived at St. Mary’s, etc.",
            "Doctor Hale and Missus Finch arrived at Saint Mary’s, et cetera.",
        ),
        ("The A.I. was built.", "The A I was built."),
        ("J. R. Marlowe agreed.", "J R Marlowe agreed."),
        (
            "It is closed, i.e. locked.",
            "It is closed, that is locked.",
        ),
        ("“Call the FBI.”", "“Call the FBI.”"),
    ]);
}

#[test]
fn noises_are_short_words_or_silence_and_never_held() {
    check(&[
        ("“Ahh… so that’s how it is.”", "“Ah, so that’s how it is.”"),
        ("“Haa… haa…”", ""),
        ("“Ngh…!”", ""),
        ("“Mmm… that hits the spot.”", "“Hmm, that hits the spot.”"),
        ("“Uwaaaah!” he screamed.", "“Wah!” he screamed."),
        (
            "“Hmph! It’s not like that.”",
            "“Humph! It’s not like that.”",
        ),
        (
            "“Nooooo!” she cried. “Give it baaaack!”",
            "“No!” she cried. “Give it back!”",
        ),
        ("“Hahaha!”", "“Ha ha ha!”"),
        (
            "That was sooo sweeeet and looong.",
            "That was so sweet and long.",
        ),
        ("Ha! I knew it.", "Ha! I knew it."),
        ("Ugh, my head…", "Ugh, my head."),
    ]);
}

#[test]
fn stuttering_repeats_small_words_and_smooths_the_rest() {
    check(&[
        ("“W-what are you doing?”", "“What, what are you doing?”"),
        (
            "“I-I didn’t mean it, I s-swear.”",
            "“I, I didn’t mean it, I swear.”",
        ),
        ("“Th-that’s impossible!”", "“That’s impossible!”"),
        ("A well-known T-shirt.", "A well-known T-shirt."),
    ]);
}

#[test]
fn shouting_capitals_become_words_and_acronyms_stay() {
    check(&[
        ("“STOP RIGHT THERE!”", "“Stop right there!”"),
        ("The sign said DO NOT ENTER.", "The sign said do not enter."),
        ("“I will NEVER forgive you.”", "“I will never forgive you.”"),
        ("NASA and the FBI.", "NASA and the FBI."),
    ]);
}

#[test]
fn punctuation_brackets_and_scene_breaks_become_plain_pauses() {
    check(&[
        ("He waited… and waited…", "He waited, and waited."),
        (
            "The answer—if any—lay there.",
            "The answer, if any, lay there.",
        ),
        ("“But I—”", "“But I.”"),
        (
            "The sign (upside down) fell.",
            "The sign, upside down, fell.",
        ),
        ("A *miracle*, but _only_ luck.", "A miracle, but only luck."),
        (
            "“Wait, what?!” she said… “Really?!”",
            "“Wait, what?” she said. “Really?”",
        ),
        (
            "『Second Dawn』 was its name.",
            "“Second Dawn” was its name.",
        ),
        ("“…”", ""),
        ("***", ""),
        ("◇ ◇ ◇", ""),
        (
            "The path/road split & vanished.",
            "The path or road split and vanished.",
        ),
        ("He bowed.[1]", "He bowed."),
        (
            "A haori [TN: a jacket] over it.",
            "A haori, translator’s note, a jacket, over it.",
        ),
        ("Yes~ ♪", "Yes."),
    ]);
}

#[test]
fn long_vowel_marks_are_written_plainly_and_other_scripts_stay_untouched() {
    check(&[
        ("Yūko met Zoë at the café.", "Yuko met Zoe at the cafe."),
        ("彼は「行く」と言った。", "彼は“行く”と言った。"),
    ]);

    assert_eq!(Language::of("彼は行くと言った。"), Language::Japanese);
    assert_eq!(Language::of("他走了。"), Language::Chinese);
    assert_eq!(Language::of("그는 갔다."), Language::Korean);
    assert_eq!(Language::of("Он ушёл."), Language::Russian);
    assert_eq!(
        Language::of("He said 猫 to the cat again."),
        Language::English
    );
}

#[test]
fn corrections_match_whole_words_in_any_case_and_the_longest_wins() {
    let entry = |written: &str, spoken: &str| Correction {
        written: written.to_owned(),
        spoken: spoken.to_owned(),
    };
    let corrections = [
        entry("Rem", "Remm"),
        entry("Rem Vale", "Remm Vahl"),
        entry("", "nothing"),
    ];

    let script = Script::new("Rem Vale and REM remember.", &corrections);

    assert_eq!(script.text(), "Remm Vahl and Remm remember.");
}

#[test]
fn every_spoken_word_points_back_to_the_bytes_it_came_from() {
    let source = "“W-what?” Dr. Hale paid $45 in 1847.";
    let script = Script::new(source, &[]);

    let words = script
        .words()
        .into_iter()
        .map(|(range, _)| &source[range])
        .collect::<Vec<_>>();

    assert_eq!(
        words,
        ["W-what", "Dr.", "Hale", "paid", "$45", "in", "1847"]
    );
}
