const VOWEL_LETTERS: &str = "aeiou";

const SYLLABLE_STARTS: [(&str, &str); 38] = [
    ("sh", "ʃ"),
    ("ch", "ʧ"),
    ("ts", "ts"),
    ("ky", "kj"),
    ("gy", "ɡj"),
    ("ny", "nj"),
    ("hy", "hj"),
    ("by", "bj"),
    ("py", "pj"),
    ("my", "mj"),
    ("ry", "ɹj"),
    ("jy", "ʤ"),
    ("kk", "k"),
    ("tt", "t"),
    ("pp", "p"),
    ("ss", "s"),
    ("mm", "m"),
    ("nn", "n"),
    ("k", "k"),
    ("g", "ɡ"),
    ("s", "s"),
    ("z", "z"),
    ("j", "ʤ"),
    ("t", "t"),
    ("d", "d"),
    ("n", "n"),
    ("h", "h"),
    ("f", "f"),
    ("b", "b"),
    ("p", "p"),
    ("m", "m"),
    ("y", "j"),
    ("r", "ɹ"),
    ("w", "w"),
    ("tch", "ʧ"),
    ("ssh", "ʃ"),
    ("tts", "ts"),
    ("", ""),
];

const SPELLINGS: [(&str, &str); 71] = [
    ("ough", "O"),
    ("augh", "ɔ"),
    ("eigh", "A"),
    ("tion", "ʃən"),
    ("sion", "ʒən"),
    ("igh", "I"),
    ("tch", "ʧ"),
    ("dge", "ʤ"),
    ("sch", "ʃ"),
    ("aar", "ɑɹ"),
    ("aal", "ɑl"),
    ("air", "ɛɹ"),
    ("ear", "ɪɹ"),
    ("eer", "ɪɹ"),
    ("oor", "ɔɹ"),
    ("our", "ɔɹ"),
    ("th", "θ"),
    ("sh", "ʃ"),
    ("ch", "ʧ"),
    ("ph", "f"),
    ("wh", "w"),
    ("ck", "k"),
    ("ng", "ŋ"),
    ("qu", "kw"),
    ("kn", "n"),
    ("wr", "ɹ"),
    ("gh", "ɡ"),
    ("aa", "ɑ"),
    ("ai", "A"),
    ("ay", "A"),
    ("au", "ɔ"),
    ("aw", "ɔ"),
    ("ee", "i"),
    ("ea", "i"),
    ("ei", "A"),
    ("ey", "i"),
    ("eu", "u"),
    ("ew", "u"),
    ("ie", "i"),
    ("oa", "O"),
    ("oe", "O"),
    ("oi", "Y"),
    ("oy", "Y"),
    ("oo", "u"),
    ("ou", "W"),
    ("ow", "O"),
    ("ue", "u"),
    ("ui", "u"),
    ("ar", "ɑɹ"),
    ("er", "əɹ"),
    ("ir", "ɜɹ"),
    ("or", "ɔɹ"),
    ("ur", "ɜɹ"),
    ("b", "b"),
    ("d", "d"),
    ("f", "f"),
    ("h", "h"),
    ("j", "ʤ"),
    ("k", "k"),
    ("l", "l"),
    ("m", "m"),
    ("n", "n"),
    ("p", "p"),
    ("q", "k"),
    ("r", "ɹ"),
    ("s", "s"),
    ("t", "t"),
    ("v", "v"),
    ("w", "w"),
    ("x", "ks"),
    ("z", "z"),
];

struct Syllable {
    start: &'static str,
    vowel: &'static str,
    end: &'static str,
}

fn is_vowel(letter: char) -> bool {
    VOWEL_LETTERS.contains(letter)
}

fn japanese(word: &str) -> Option<Vec<Syllable>> {
    let mut rest = word;
    let mut syllables = Vec::new();

    while !rest.is_empty() {
        let length = rest.find(is_vowel)?;
        let (_, start) = SYLLABLE_STARTS
            .iter()
            .find(|(letters, _)| *letters == &rest[..length])?;

        rest = &rest[length..];

        let letter = rest.chars().next()?;
        let mut width = 1;
        let mut vowel = match letter {
            'a' => "ɑ",
            'i' => "i",
            'u' => "u",
            'e' => "A",
            _ => "O",
        };

        if letter == 'a' && rest.starts_with("ai") {
            vowel = "I";
            width = 2;
        } else if ["uu", "ou", "oo", "ei", "ii", "aa"]
            .iter()
            .any(|pair| rest.starts_with(pair))
        {
            width = 2;
        }
        rest = &rest[width..];

        let nasal = rest.starts_with('n')
            && !rest[1..].starts_with(is_vowel)
            && !rest[1..].starts_with('y');

        if nasal {
            rest = &rest[1..];
        }
        syllables.push(Syllable {
            start,
            vowel,
            end: if nasal { "n" } else { "" },
        });
    }
    (syllables.len() > 1).then_some(syllables)
}

fn from_syllables(syllables: &[Syllable]) -> String {
    let stressed = syllables.len().saturating_sub(2);

    syllables
        .iter()
        .enumerate()
        .map(|(index, syllable)| {
            let stress = if index == stressed { "ˈ" } else { "" };
            let vowel = match syllable.vowel {
                "A" if index + 1 < syllables.len() => "ɛ",
                "ɑ" if index != stressed && index + 1 == syllables.len() => "ə",
                vowel => vowel,
            };

            format!("{}{stress}{vowel}{}", syllable.start, syllable.end)
        })
        .collect()
}

fn single_vowel(letter: char, open: bool, last: bool, first: bool) -> &'static str {
    match (letter, open, last) {
        ('a', _, true) => "ə",
        ('a', true, _) => "A",
        ('a', ..) => "æ",
        ('e', _, true) if first => "i",
        ('e', _, true) => "",
        ('e', true, _) => "i",
        ('e', ..) => "ɛ",
        ('i', _, true) => "i",
        ('i', true, _) => "I",
        ('i', ..) => "ɪ",
        ('o', _, true) | ('o', true, _) => "O",
        ('o', ..) => "ɑ",
        ('u', _, true) | ('u', true, _) => "u",
        ('u', ..) => "ʌ",
        ('y', _, true) => "i",
        ('y', true, _) if first => "j",
        ('y', ..) => "ɪ",
        _ => "",
    }
}

fn western(word: &str) -> String {
    let letters = word.chars().collect::<Vec<_>>();
    let mut phones = String::new();
    let mut stressed = false;
    let mut index = 0;

    while index < letters.len() {
        let rest = letters[index..].iter().collect::<String>();
        let letter = letters[index];

        if index > 0 && letter == letters[index - 1] && !is_vowel(letter) {
            index += 1;
            continue;
        }

        let soft = letters
            .get(index + 1)
            .is_some_and(|next| matches!(next, 'e' | 'i' | 'y'));
        let (phone, width) = match letter {
            'c' if !rest.starts_with("ch") && !rest.starts_with("ck") => {
                (if soft { "s" } else { "k" }, 1)
            }
            'g' if !rest.starts_with("gh") => (if soft && index > 0 { "ʤ" } else { "ɡ" }, 1),
            _ => match SPELLINGS
                .iter()
                .find(|(spelling, _)| rest.starts_with(spelling))
            {
                Some((spelling, phone)) => (*phone, spelling.len()),
                None => {
                    let next = letters.get(index + 1);
                    let after = letters.get(index + 2);

                    let open = next.is_some_and(|c| !is_vowel(*c) && *c != 'x')
                        && after.is_some_and(|c| *c == 'e' && index + 3 == letters.len())
                        || next.is_some_and(|c| is_vowel(*c));

                    (
                        single_vowel(letter, open, index + 1 == letters.len(), index == 0),
                        letter.len_utf8(),
                    )
                }
            },
        };
        let sounded = phone
            .chars()
            .next()
            .is_some_and(|c| "AIOWYaiuæɑɔəɛɜɪʊʌ".contains(c));

        if sounded && !stressed && !phone.starts_with('ə') {
            phones.push('ˈ');
            stressed = true;
        }
        phones.push_str(phone);
        index += width;
    }
    phones
}

pub(super) fn guess(word: &str) -> Option<String> {
    let lower = word
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect::<String>();
    let sayable = lower.chars().any(|c| is_vowel(c) || c == 'y');

    if lower.len() < 2 || !sayable {
        return None;
    }

    let phones = match japanese(&lower) {
        Some(syllables) => from_syllables(&syllables),
        None => western(&lower),
    };

    Some(phones).filter(|phones| !phones.is_empty())
}

#[cfg(test)]
mod tests {
    use super::guess;

    #[test]
    fn japanese_names_are_said_by_syllable_with_an_english_stress() {
        for (word, phones) in [
            ("Subaru", "subˈɑɹu"),
            ("Natsuki", "nɑtsˈuki"),
            ("Haruki", "hɑɹˈuki"),
            ("Kenshin", "kˈɛnʃin"),
            ("Yuko", "jˈukO"),
            ("Ryuunosuke", "ɹjunOsˈukA"),
            ("Hokkaido", "hOkˈIdO"),
        ] {
            assert_eq!(guess(word).as_deref(), Some(phones), "{word}");
        }
    }

    #[test]
    fn other_names_follow_english_spelling() {
        for (word, phones) in [
            ("Garfiel", "ɡˈɑɹfil"),
            ("Roswaal", "ɹˈɑswɑl"),
            ("Marlowe", "mˈɑɹlO"),
            ("Crusch", "kɹˈʌʃ"),
            ("Puck", "pˈʌk"),
        ] {
            assert_eq!(guess(word).as_deref(), Some(phones), "{word}");
        }
    }

    #[test]
    fn letter_groups_without_a_vowel_are_left_for_spelling() {
        assert_eq!(guess("Xqz"), None);
        assert_eq!(guess("B"), None);
    }
}
