const LETTERS: [&str; 34] = [
    "FBI", "CIA", "NASA", "USA", "UK", "EU", "UN", "TV", "PC", "DNA", "ID", "AI", "CEO", "VIP",
    "RPG", "MMO", "HP", "MP", "MC", "NPC", "DJ", "GPS", "ATM", "UFO", "DVD", "CD", "SOS", "NATO",
    "IQ", "EXP", "XP", "MVP", "QA", "OP",
];
const REPEATABLE: [&str; 22] = [
    "i", "what", "that", "you", "but", "no", "why", "who", "he", "she", "it", "we", "they", "how",
    "where", "when", "this", "yes", "and", "my", "don't", "it's",
];

pub(super) enum Noise {
    Quiet,
    Word(&'static str),
}

pub(super) fn is_acronym(word: &str) -> bool {
    LETTERS.contains(&word)
}

pub(super) fn has_vowel(word: &str) -> bool {
    word.chars()
        .any(|c| matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y'))
}

pub(super) fn noise(word: &str) -> Option<Noise> {
    let mut shape = String::new();

    for letter in word.to_lowercase().chars() {
        if !shape.ends_with(letter) {
            shape.push(letter);
        }
    }

    let doubled = |letter: char| word.to_lowercase().matches(letter).count() >= 2;

    Some(match shape.as_str() {
        "ngh" | "nh" | "hn" | "hng" | "ng" | "n" | "kh" | "guh" | "kuh" | "mph" | "mh" | "hf"
        | "huf" | "hah" | "nguh" | "ungh" | "unh" | "nhg" | "gh" | "hk" | "gk" | "khk"
            if word.chars().count() > 1 =>
        {
            Noise::Quiet
        }
        "ha" if doubled('a') => Noise::Quiet,
        "ah" if doubled('a') || doubled('h') => Noise::Word("ah"),
        "a" if doubled('a') => Noise::Word("ah"),
        "oh" if doubled('o') || doubled('h') => Noise::Word("oh"),
        "o" if doubled('o') && word.chars().count() > 2 => Noise::Word("oh"),
        "uh" if doubled('u') || doubled('h') => Noise::Word("uh"),
        "eh" if doubled('e') || doubled('h') => Noise::Word("eh"),
        "ehe" | "hehe" | "eheh" | "hehehe" => Noise::Word("heh heh"),
        "haha" | "hahaha" | "hahahaha" | "ahaha" | "ahahaha" | "bwahaha" | "gahaha" => {
            Noise::Word("ha ha ha")
        }
        "hihi" | "hihihi" => Noise::Word("hee hee"),
        "m" | "hm" | "mhm" | "um" if word.chars().count() > 1 => match shape.as_str() {
            "mhm" => Noise::Word("mm-hmm"),
            "um" => Noise::Word("um"),
            _ => Noise::Word("hmm"),
        },
        "hmph" | "hmpf" | "humph" | "hmf" => Noise::Word("humph"),
        "ugh" | "urgh" | "argh" | "gah" | "agh" | "augh" | "arg" => match shape.as_str() {
            "ugh" | "urgh" => Noise::Word("ugh"),
            "gah" => Noise::Word("gah"),
            _ => Noise::Word("argh"),
        },
        "tch" | "tsk" | "tsch" | "che" | "chi" if word.chars().count() == 3 => Noise::Word("tsk"),
        "sh" if word.chars().count() > 2 => Noise::Word("shush"),
        "ps" | "pst" => Noise::Word("psst"),
        "gr" | "br" => Noise::Quiet,
        "uwah" | "uwa" | "wah" | "uwo" | "uwoh" => Noise::Word("wah"),
        "kya" | "kyah" | "gya" | "gyah" | "hya" | "hyah" => Noise::Word("ah"),
        _ => return None,
    })
}

pub(super) fn shorten(word: &str) -> String {
    let letters = word.chars().collect::<Vec<_>>();
    let mut out = String::with_capacity(word.len());
    let mut index = 0;

    while index < letters.len() {
        let letter = letters[index].to_ascii_lowercase();
        let run = letters[index..]
            .iter()
            .take_while(|c| c.to_ascii_lowercase() == letter)
            .count();
        let rest = letters[index + run..]
            .iter()
            .collect::<String>()
            .to_lowercase();

        let kept = if run < 3 || !letter.is_alphabetic() {
            run
        } else {
            match letter {
                'e' => 2,
                'o' if rest.is_empty() => 1,
                'o' if ["ng", "v", "p", "s", "n", "h", "w", "r", "u"]
                    .iter()
                    .any(|end| rest.starts_with(end)) =>
                {
                    1
                }
                'o' => 2,
                'l' | 's' | 'f' if index > 0 && rest.is_empty() => 2,
                _ => 1,
            }
        };

        out.extend(&letters[index..index + kept]);
        index += run;
    }
    out
}

pub(super) fn repeats(word: &str) -> bool {
    REPEATABLE.contains(&word.to_lowercase().replace('’', "'").as_str())
}

pub(super) fn plain_letter(letter: char) -> Option<&'static str> {
    Some(match letter {
        'ā' | 'à' | 'á' | 'â' | 'ã' => "a",
        'ē' | 'è' | 'é' | 'ê' | 'ë' => "e",
        'ī' | 'ì' | 'í' | 'î' | 'ï' => "i",
        'ō' | 'ò' | 'ó' | 'ô' | 'õ' => "o",
        'ū' | 'ù' | 'ú' | 'û' => "u",
        'Ā' | 'À' | 'Á' | 'Â' => "A",
        'Ē' | 'È' | 'É' | 'Ê' => "E",
        'Ī' | 'Í' => "I",
        'Ō' | 'Ó' | 'Ô' => "O",
        'Ū' | 'Ú' => "U",
        _ => return None,
    })
}

pub(super) fn abbreviation(word: &str, before_name: bool) -> Option<&'static str> {
    Some(match word.to_lowercase().as_str() {
        "mr." => "Mister",
        "mrs." => "Missus",
        "ms." => "Miss",
        "dr." => "Doctor",
        "prof." => "Professor",
        "sr." => "Senior",
        "jr." => "Junior",
        "st." if before_name => "Saint",
        "st." => "Street",
        "etc." => "et cetera",
        "vs." => "versus",
        "rev." => "Reverend",
        "dept." => "department",
        "fig." => "figure",
        "lt." => "Lieutenant",
        "capt." => "Captain",
        "sgt." => "Sergeant",
        "col." => "Colonel",
        "gen." => "General",
        "vol." => "volume",
        "ch." => "chapter",
        "approx." => "approximately",
        "i.e." => "that is",
        "e.g." => "for example",
        _ => return None,
    })
}

pub(super) fn unit(symbol: &str, single: bool) -> Option<&'static str> {
    let (one, many) = match symbol {
        "kg" => ("kilogram", "kilograms"),
        "g" => ("gram", "grams"),
        "mg" => ("milligram", "milligrams"),
        "km/h" | "kph" => ("kilometer per hour", "kilometers per hour"),
        "km" => ("kilometer", "kilometers"),
        "m" => ("meter", "meters"),
        "cm" => ("centimeter", "centimeters"),
        "mm" => ("millimeter", "millimeters"),
        "mph" => ("mile per hour", "miles per hour"),
        "lb" | "lbs" => ("pound", "pounds"),
        "oz" => ("ounce", "ounces"),
        "ft" => ("foot", "feet"),
        "mi" => ("mile", "miles"),
        "l" | "L" => ("liter", "liters"),
        "ml" | "mL" => ("milliliter", "milliliters"),
        "°C" | "℃" => ("degree Celsius", "degrees Celsius"),
        "°F" | "℉" => ("degree Fahrenheit", "degrees Fahrenheit"),
        "°" => ("degree", "degrees"),
        "%" => ("percent", "percent"),
        "GB" => ("gigabyte", "gigabytes"),
        "MB" => ("megabyte", "megabytes"),
        _ => return None,
    };

    Some(if single { one } else { many })
}

pub(super) fn plain_quote(symbol: char) -> Option<char> {
    match symbol {
        '「' | '『' | '«' | '〈' | '《' | '〝' | '“' => Some('“'),
        '」' | '』' | '»' | '〉' | '》' | '〞' | '”' => Some('”'),
        _ => None,
    }
}
