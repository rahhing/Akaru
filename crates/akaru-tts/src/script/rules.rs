use std::{ops::Range, sync::LazyLock};

use regex::{Captures, Regex};

use super::{Correction, Language, Script, numbers, words};

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("reading rule pattern")
}

macro_rules! patterns {
    ($($name:ident = $text:expr;)+) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| pattern($text));)+
    };
}

patterns! {
    FOOTNOTE = r"\A\[(?:\d{1,3}|[a-z]|note \d+)\]";
    TRANSLATOR = r"(?i)\A[\[(]\s*(?:TN|T/N|TL ?note|TL|TLN|translator['’]?s?['’]? note|A/N|AN|author['’]?s? note|note)\s*[:;–—-]\s*([^\])]+)[\])]";
    LINK = r"\A(?:https?://|www\.)\S+";
    MONEY = r"\A([$€£¥])(\d[\d,]*(?:\.\d+)?)(?:\s?(million|billion|thousand))?";
    CLOCK = r"(?i)\A(\d{1,2}):(\d{2})(?::\d{2})?(?:\s?([ap])\.?m\b\.?)?";
    HOUR = r"(?i)\A(\d{1,2})\s?([ap])\.?m\b\.?";
    FRACTION = r"\A(\d{1,2})/(\d{1,3})";
    SPAN = r"\A(\d+(?:\.\d+)?)\s?[-–—]\s?(\d+(?:\.\d+)?)";
    NUMBER = r"\A([-−]?)(\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d+(?:\.\d+)?)(st\b|nd\b|rd\b|th\b|s\b)?";
    UNIT = r"\A\s?(km/h|kph|mph|kg|km|cm|mm|mg|ml|mL|lbs?|oz|ft|mi|GB|MB|°C|°F|℃|℉|°|%|g|m|l|L)";
    NUMERO = r"\A(?:No\.|Nr\.|#|№)\s?(\d)";
    SHORT = r"(?i)\A(?:i\.e\.|e\.g\.|mr\.|mrs\.|ms\.|dr\.|prof\.|sr\.|jr\.|st\.|etc\.|vs\.|rev\.|dept\.|fig\.|lt\.|capt\.|sgt\.|col\.|gen\.|vol\.|ch\.|approx\.)";
    INITIALS = r"\A(?:[A-Z]\.\s?)+";
    STUTTER = r"\A((?:\p{L}{1,3}[-–—])+)(\p{L}[\p{L}\p{M}'’]*)";
    WORD = r"\A[\p{L}\p{M}]+(?:['’][\p{L}\p{M}]+)*";
    ROMAN = r"\A[IVXLC]+\b";
    HEADING = r"(?i)(?:chapter|part|book|volume|act|arc|section|episode|scene|phase|war|stage|level|type|class|mark|vol\.)\s+\z";
    RULER = r"(?:King|Queen|Pope|Emperor|Empress|Tsar|Prince|Princess|Duke|Lord|Sir)\s+\p{Lu}\p{Ll}+\s+\z";
    NAME = r"\p{Lu}\p{Ll}+\s+\z";
    DATED = r"(?i)(?:\b(?:in|since|by|from|until|till|of|year|and|to|before|after|around|circa|early|late|summer|winter|spring|autumn|fall)|(?:january|february|march|april|may|june|july|august|september|october|november|december)(?:\s+\w+)?,?)\s+\z";
    DASH = r"\A\s*(?:[—–―]+|-{2,}|\s-)\s*";
    DOTS = r"\A\s*(?:…|\.{2,}|。{2,}|・{2,}|‥)(?:\s*[….‥・])*";
    TITLE = r"(?i)\A\W*(?:chapter|part|book|volume|act|arc|section|episode|scene|phase|vol\.)\s+\S+\z";
    MARKS = r"\A[!?！？‽]+";
    JOINED = r"\A\s?/\s?";
}

struct Reader<'a> {
    script: &'a mut Script,
    source: &'a str,
    corrections: Vec<(&'a str, &'a str)>,
    at: usize,
}

pub(super) fn write(script: &mut Script, source: &str, corrections: &[Correction]) {
    let mut corrections = corrections
        .iter()
        .map(|entry| (entry.written.trim(), entry.spoken.trim()))
        .filter(|(written, _)| !written.is_empty())
        .collect::<Vec<_>>();

    corrections.sort_by_key(|(written, _)| std::cmp::Reverse(written.len()));

    let mut reader = Reader {
        script,
        source,
        corrections,
        at: 0,
    };

    while reader.at < source.len() {
        reader.step();
    }
}

fn number(value: &str, singular: &mut bool) -> String {
    *singular = value == "1";
    numbers::expand(value)
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    fn before(&self) -> &'a str {
        &self.source[..self.at]
    }

    fn find(&self, rule: &LazyLock<Regex>) -> Option<Captures<'a>> {
        rule.captures(self.rest())
    }

    fn take(&mut self, length: usize) -> Range<usize> {
        let range = self.at..self.at + length;

        self.at = range.end;
        range
    }

    fn say(&mut self, length: usize, words: &str) {
        let range = self.take(length);

        self.script.say(range, words);
    }

    fn at_word_start(&self) -> bool {
        !self
            .before()
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    }

    fn step(&mut self) {
        let Some(next) = self.rest().chars().next() else {
            return;
        };

        if self.at_word_start() && self.corrected() {
            return;
        }
        if self.note() || self.pause() {
            return;
        }
        if next.is_whitespace() {
            self.script.space();
            self.take(next.len_utf8());
            return;
        }
        if self.script.language == Language::English && self.at_word_start() && self.english() {
            return;
        }
        if next.is_alphabetic() {
            self.word();
            return;
        }
        self.symbol(next);
    }

    fn corrected(&mut self) -> bool {
        let rest = self.rest();
        let found = self.corrections.iter().find(|(written, _)| {
            rest.get(..written.len())
                .is_some_and(|start| start.to_lowercase() == written.to_lowercase())
                && !rest[written.len()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric)
        });
        let Some(&(written, spoken)) = found else {
            return false;
        };

        self.say(written.len(), spoken);
        true
    }

    fn note(&mut self) -> bool {
        if let Some(found) = self.find(&FOOTNOTE) {
            self.take(found[0].len());
            return true;
        }
        if let Some(found) = self.find(&LINK) {
            self.say(found[0].len(), "link");
            return true;
        }

        let Some(found) = self.find(&TRANSLATOR) else {
            return false;
        };
        let body = found.get(1).expect("note body").range();
        let start = self.at;

        self.script.mark(',');
        self.script.space();
        self.script
            .say(start..start + body.start, "translator’s note");
        self.script.mark(',');
        self.script.space();

        let inner = &self.source[..start + body.end];
        let mut reader = Reader {
            script: self.script,
            source: inner,
            corrections: self.corrections.clone(),
            at: start + body.start,
        };

        while reader.at < inner.len() {
            reader.step();
        }
        self.at = start + found[0].len();
        self.script.mark(',');
        true
    }

    fn pause(&mut self) -> bool {
        let titled = TITLE.is_match(self.before());
        let mut splits = false;
        let (length, mark) = if let Some(found) = self.find(&DOTS) {
            splits = true;
            (found[0].len(), ',')
        } else if let Some(found) = self.find(&DASH) {
            let negative = found[0].ends_with('-')
                && self.rest()[found[0].len()..].starts_with(|c: char| c.is_ascii_digit());

            if negative {
                return false;
            }
            splits = titled;
            (found[0].len(), ',')
        } else if let Some(found) = self.find(&MARKS) {
            let question = found[0].contains(['?', '？', '‽']);

            (found[0].len(), if question { '?' } else { '!' })
        } else {
            return false;
        };

        self.take(length);

        let closes = self
            .rest()
            .trim_start_matches(char::is_whitespace)
            .chars()
            .next()
            .is_none_or(|c| "”\"』」)".contains(c));
        let next = self
            .rest()
            .trim_start_matches(|c: char| c.is_whitespace() || "“\"".contains(c));
        let speaker = next
            .strip_prefix('I')
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
        let new_sentence = splits && next.starts_with(char::is_uppercase) && !speaker;

        self.script
            .mark(if mark == ',' && (closes || new_sentence) {
                '.'
            } else {
                mark
            });
        if !closes {
            self.script.space();
        }
        true
    }

    fn english(&mut self) -> bool {
        self.amount() || self.numeral() || self.abbreviation() || self.stutter()
    }

    fn amount(&mut self) -> bool {
        let mut single = false;

        if let Some(found) = self.find(&MONEY) {
            let value = number(&found[2], &mut single);
            let scale = found.get(3).map_or("", |scale| scale.as_str());
            let name = match (&found[1], single && scale.is_empty()) {
                ("$", true) => "dollar",
                ("$", false) => "dollars",
                ("€", true) => "euro",
                ("€", false) => "euros",
                ("£", true) => "pound",
                ("£", false) => "pounds",
                _ => "yen",
            };

            self.say(
                found[0].len(),
                &format!("{value} {scale} {name}").replace("  ", " "),
            );
            return true;
        }
        if let Some(found) = self.find(&CLOCK) {
            let hour = found[1].parse::<u64>().unwrap_or_default();
            let minute = found[2].parse::<u64>().unwrap_or_default();

            if hour < 25 && minute < 60 {
                let mut text = numbers::count(hour);

                match minute {
                    0 if found.get(3).is_none() => text.push_str(" o’clock"),
                    0 => {}
                    1..10 => text.push_str(&format!(" oh {}", numbers::count(minute))),
                    _ => text.push_str(&format!(" {}", numbers::count(minute))),
                }
                if let Some(half) = found.get(3) {
                    text.push_str(&format!(" {} M", half.as_str().to_uppercase()));
                }
                self.say(found[0].len(), &text);
                self.end_after_dot(&found[0]);
                return true;
            }
        }
        if let Some(found) = self.find(&HOUR) {
            let hour = found[1].parse::<u64>().unwrap_or_default();

            self.say(
                found[0].len(),
                &format!("{} {} M", numbers::count(hour), found[2].to_uppercase()),
            );
            self.end_after_dot(&found[0]);
            return true;
        }
        if let Some(found) = self.find(&FRACTION) {
            let top = found[1].parse::<u64>().unwrap_or_default();
            let bottom = found[2].parse::<u64>().unwrap_or_default();

            let text = match (top, bottom) {
                (24, 7) => "twenty four seven".to_owned(),
                (1, 2) => "one half".to_owned(),
                (1, 4) => "one quarter".to_owned(),
                (3, 4) => "three quarters".to_owned(),
                (1, 3..=20) => format!("one {}", numbers::place(bottom)),
                (2..=19, 3..=20) if top < bottom => {
                    format!("{} {}s", numbers::count(top), numbers::place(bottom))
                }
                _ => format!("{} out of {}", numbers::count(top), numbers::count(bottom)),
            };

            self.say(found[0].len(), &text);
            return true;
        }
        if let Some(found) = self.find(&SPAN) {
            let text = format!(
                "{} to {}",
                self.plain_number(&found[1]),
                self.plain_number(&found[2])
            );

            self.say(found[0].len(), &text);
            self.unit(false);
            return true;
        }
        if let Some(found) = self.find(&NUMERO) {
            let digit = found.get(1).expect("number").start();

            self.say(digit, "number");
            self.script.space();
            return true;
        }

        let Some(found) = self.find(&NUMBER) else {
            return false;
        };
        let suffix = found.get(3).map_or("", |suffix| suffix.as_str());
        let value = &found[2];

        let mut text = if suffix == "s" {
            plural(&self.plain_number(value))
        } else if suffix.is_empty() {
            self.plain_number(value)
        } else {
            numbers::expand(&format!("{value}{suffix}"))
        };

        if !found[1].is_empty() {
            text = format!("minus {text}");
        }
        single = value == "1";
        self.say(found[0].len(), &text);
        if suffix.is_empty() {
            self.unit(single);
        }
        true
    }

    fn end_after_dot(&mut self, matched: &str) {
        let ends = matched.ends_with('.')
            && self
                .rest()
                .trim_start()
                .chars()
                .next()
                .is_none_or(|c| c.is_uppercase() || "”\"".contains(c));

        if ends {
            self.script.mark('.');
        }
    }

    fn plain_number(&self, value: &str) -> String {
        let year = value
            .parse::<u64>()
            .ok()
            .filter(|year| value.len() == 4 && (1100..2100).contains(year));

        match year {
            Some(year) if DATED.is_match(self.before()) => numbers::year(year),
            _ => numbers::expand(value),
        }
    }

    fn unit(&mut self, single: bool) {
        let Some(found) = self.find(&UNIT) else {
            return;
        };
        let after = &self.rest()[found[0].len()..];

        if found[1].ends_with(char::is_alphabetic) && after.starts_with(char::is_alphanumeric) {
            return;
        }
        if let Some(name) = words::unit(&found[1], single) {
            self.script.space();
            self.say(found[0].len(), name);
        }
    }

    fn numeral(&mut self) -> bool {
        let Some(found) = self.find(&ROMAN) else {
            return false;
        };
        let text = &found[0];
        let Some(value) = numbers::roman(text) else {
            return false;
        };
        let before = self.before();

        let spoken = if HEADING.is_match(before) {
            numbers::count(value)
        } else if RULER.is_match(before) || (text.len() > 1 && NAME.is_match(before)) {
            format!("the {}", numbers::place(value))
        } else {
            return false;
        };

        self.say(text.len(), &spoken);
        true
    }

    fn abbreviation(&mut self) -> bool {
        if let Some(found) = self.find(&SHORT) {
            let text = &found[0];
            let after = self.rest()[text.len()..].trim_start().chars().next();

            let Some(words) = words::abbreviation(text, after.is_some_and(char::is_uppercase))
            else {
                return false;
            };

            self.say(text.len(), words);
            if after.is_none() || after.is_some_and(|c| "”\"".contains(c)) {
                self.script.mark('.');
            }
            return true;
        }

        let Some(found) = self.find(&INITIALS) else {
            return false;
        };
        let text = &found[0];
        let letters = text
            .chars()
            .filter(|c| c.is_alphabetic())
            .map(String::from)
            .collect::<Vec<_>>();
        let after = self.rest()[text.len()..].chars().next();

        let sentence_end = letters.len() == 1
            && !after.is_some_and(char::is_uppercase)
            && !text.ends_with(char::is_whitespace);

        if sentence_end {
            return false;
        }

        let spaced = text.ends_with(char::is_whitespace);

        self.say(text.trim_end().len(), &letters.join(" "));
        if after.is_none() || after.is_some_and(|c| "”\"".contains(c)) {
            self.script.mark('.');
        } else if spaced {
            self.script.space();
        }
        true
    }

    fn stutter(&mut self) -> bool {
        let Some(found) = self.find(&STUTTER) else {
            return false;
        };
        let word = &found[2];
        let lower = word.to_lowercase();

        let stammers = found[1].split(['-', '–', '—']).all(|part| {
            let part = part.to_lowercase();

            part.is_empty()
                || (lower.starts_with(&part) && part != lower)
                || (part == lower && part.chars().count() == 1)
        });

        if !stammers {
            return false;
        }

        let first = self.script.text.is_empty() || self.script.text.ends_with('“');
        let word = if first {
            let mut letters = word.chars();

            letters
                .next()
                .map(|c| c.to_uppercase().chain(letters).collect::<String>())
                .unwrap_or_default()
        } else {
            word.to_owned()
        };
        let spoken = if words::repeats(&word) {
            let again = if lower == "i" || lower.starts_with("i’") || lower.starts_with("i'") {
                word.clone()
            } else {
                lower
            };

            format!("{word}, {again}")
        } else {
            word
        };

        self.say(found[0].len(), &spoken);
        true
    }

    fn shouted(&self, word: &str) -> bool {
        word.chars().count() > 1
            && word.chars().all(|c| !c.is_lowercase())
            && !words::is_acronym(word)
            && words::has_vowel(word)
    }

    fn word(&mut self) {
        let Some(found) = self.find(&WORD) else {
            let length = self.rest().chars().next().map_or(1, char::len_utf8);

            self.take(length);
            return;
        };
        let source = &found[0];

        if self.script.language != Language::English {
            self.say(source.len(), source);
            return;
        }
        if source == "TV" || words::is_acronym(source) {
            self.say(source.len(), source);
            return;
        }
        if self.noise(source) {
            return;
        }

        let first = self.script.text.is_empty()
            || self.script.text.ends_with(['“', ' ']) && {
                self.script
                    .text
                    .trim_end_matches([' ', '“'])
                    .chars()
                    .next_back()
                    .is_none_or(|c| ".!?".contains(c))
            };
        let mut text = source
            .chars()
            .map(|c| words::plain_letter(c).map_or_else(|| c.to_string(), str::to_owned))
            .collect::<String>();

        if self.shouted(source) {
            text = text.to_lowercase();
            if first || text == "i" || text.starts_with("i'") || text.starts_with("i’") {
                let mut letters = text.chars();

                text = letters
                    .next()
                    .map(|c| c.to_uppercase().chain(letters).collect())
                    .unwrap_or_default();
            }
        }
        self.say(source.len(), &words::shorten(&text));
    }

    fn noise(&mut self, word: &str) -> bool {
        let Some(noise) = words::noise(word) else {
            return false;
        };

        match noise {
            words::Noise::Quiet => {
                self.take(word.len());
                self.script.mark(',');
            }
            words::Noise::Word(text) => {
                let begins = self
                    .script
                    .text
                    .trim_end_matches([' ', '“'])
                    .chars()
                    .next_back()
                    .is_none_or(|c| ".!?".contains(c));
                let text = if begins {
                    let (head, tail) = text.split_at(1);

                    format!("{}{tail}", head.to_uppercase())
                } else {
                    text.to_owned()
                };

                self.say(word.len(), &text);
            }
        }
        true
    }

    fn symbol(&mut self, symbol: char) {
        let length = symbol.len_utf8();
        let english = self.script.language == Language::English;

        if symbol == '/'
            && english
            && let Some(found) = self.find(&JOINED)
            && self.rest()[found[0].len()..].starts_with(char::is_alphabetic)
            && self.before().trim_end().ends_with(char::is_alphabetic)
        {
            self.script.space();
            self.say(found[0].len(), "or");
            self.script.space();
            return;
        }

        let words = match symbol {
            '&' => "and",
            '+' => "plus",
            '=' => "equals",
            '@' => "at",
            '%' => "percent",
            _ => "",
        };

        if english && !words.is_empty() {
            self.script.space();
            self.say(length, words);
            self.script.space();
            return;
        }
        if symbol.is_numeric() {
            self.say(length, symbol.encode_utf8(&mut [0; 4]));
            return;
        }
        self.take(length);
        if !english && let Some(quote) = words::plain_quote(symbol) {
            self.script.text.push(quote);
            return;
        }
        match symbol {
            '“' | '「' | '『' | '«' | '〈' | '《' | '〝' => self.script.open('“'),
            '”' | '」' | '』' | '»' | '〉' | '》' | '〞' => self.script.close('”', '“'),
            '"' => {
                let opens = self.script.text.matches('“').count();
                let closes = self.script.text.matches('”').count();

                if opens > closes {
                    self.script.close('”', '“');
                } else {
                    self.script.open('“');
                }
            }
            '(' | '（' | '[' | '【' | ')' | '）' | ']' | '】' => {
                self.script.mark(',');
                self.script.space();
            }
            ',' | ';' | ':' | '.' => {
                self.script.mark(symbol);
            }
            '、' | '，' if english => self.script.mark(','),
            '。' if english => self.script.mark('.'),
            '、' | '，' | '。' | '；' | '：' => self.script.text.push(symbol),
            '-' if self.rest().starts_with(char::is_alphabetic)
                && self.script.text.ends_with(char::is_alphabetic) =>
            {
                self.script.text.push('-');
            }
            _ => {}
        }
    }
}

fn plural(words: &str) -> String {
    match words.strip_suffix('y') {
        Some(stem) => format!("{stem}ies"),
        None => format!("{words}s"),
    }
}
