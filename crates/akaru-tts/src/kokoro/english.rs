use std::{collections::HashMap, fs, ops::Range, path::Path, sync::LazyLock};

use regex::Regex;
use serde::Deserialize;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{Error, guess::guess};
use crate::script::numbers;

static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"-?[0-9]+(?:,[0-9]{3})*(?:\.[0-9]+)?(?:st|nd|rd|th|%)?",
        r"|(?:[A-Za-z]\.){2,}",
        r"|(?i-u:mr|mrs|ms|dr|prof|sr|jr|st|etc|vs|rev|dept|fig|no)\.",
        r"|[\p{L}\p{M}]+(?:['’][\p{L}\p{M}]+)*",
        r"|\.{3}|."
    ))
    .expect("English token pattern")
});

#[derive(Deserialize)]
#[serde(untagged)]
enum Pronunciation {
    Plain(String),
    Alternatives {
        #[serde(rename = "DEFAULT")]
        default: String,
        #[serde(rename = "None")]
        final_form: Option<String>,
    },
}

impl Pronunciation {
    fn select(&self, before_pause: bool) -> &str {
        match self {
            Self::Plain(s) => s,
            Self::Alternatives {
                default,
                final_form,
            } if before_pause => final_form.as_ref().unwrap_or(default),
            Self::Alternatives { default, .. } => default,
        }
    }
}

pub(super) struct Lexicon {
    gold: HashMap<String, Pronunciation>,
    silver: HashMap<String, String>,
    british: bool,
}

pub(super) struct Unit {
    pub(super) text: Option<Range<usize>>,
    pub(super) phones: String,
    pub(super) space: bool,
}

fn abbreviation(lower: &str) -> Option<&'static str> {
    Some(match lower {
        "mr." => "mister",
        "mrs." => "missus",
        "ms." => "miss",
        "dr." => "doctor",
        "prof." => "professor",
        "sr." => "senior",
        "jr." => "junior",
        "st." => "saint",
        "etc." => "et cetera",
        "vs." => "versus",
        "rev." => "reverend",
        "dept." => "department",
        "fig." => "figure",
        "no." => "number",
        "&" => "and",
        "+" => "plus",
        "@" => "at",
        "%" => "percent",
        _ => return None,
    })
}

fn punctuation(token: &str) -> Option<&'static str> {
    Some(match token {
        "-" | "–" | "—" => "—",
        "..." | "…" => "…",
        "." => ".",
        "," => ",",
        ";" => ";",
        ":" => ":",
        "!" => "!",
        "?" => "?",
        "“" | "‘" => "“",
        "”" | "’" => "”",
        "\"" => "\"",
        "(" | "[" => "(",
        ")" | "]" => ")",
        _ => return None,
    })
}

impl Lexicon {
    pub(super) fn load(directory: &Path, british: bool) -> Result<Self, Error> {
        let path = directory.join("misaki/data");
        let country = if british { "gb" } else { "us" };
        let gold = serde_json::from_slice(&fs::read(path.join(format!("{country}_gold.json")))?)?;
        let silver =
            serde_json::from_slice(&fs::read(path.join(format!("{country}_silver.json")))?)?;

        Ok(Self {
            gold,
            silver,
            british,
        })
    }

    fn lookup(&self, word: &str, pause: bool) -> Option<&str> {
        let lower = word.to_ascii_lowercase();
        self.gold
            .get(word)
            .or_else(|| self.gold.get(&lower))
            .map(|entry| entry.select(pause))
            .or_else(|| {
                self.silver
                    .get(word)
                    .or_else(|| self.silver.get(&lower))
                    .map(String::as_str)
            })
    }

    fn inflected(&self, word: &str) -> Option<String> {
        let reduced = if self.british { "ɪ" } else { "ᵻ" };

        if word.ends_with('s') {
            let stem = ["'s", "s", "es"]
                .into_iter()
                .find_map(|s| self.lookup(word.strip_suffix(s)?, false))
                .or_else(|| self.lookup(&format!("{}y", word.strip_suffix("ies")?), false))?;

            return Some(match stem.chars().last()? {
                'p' | 't' | 'k' | 'f' | 'θ' => format!("{stem}s"),
                's' | 'z' | 'ʃ' | 'ʒ' | 'ʧ' | 'ʤ' => format!("{stem}{reduced}z"),
                _ => format!("{stem}z"),
            });
        }

        let base = word
            .strip_suffix("ed")
            .or_else(|| word.strip_suffix("ing"))?;
        let stem = self
            .lookup(base, false)
            .or_else(|| self.lookup(&format!("{base}e"), false))
            .or_else(|| {
                let last = base.chars().last()?;
                let shorter = base.strip_suffix(last)?;
                shorter
                    .ends_with(last)
                    .then(|| self.lookup(shorter, false))?
            })?;

        if word.ends_with("ing") {
            return Some(format!("{stem}ɪŋ"));
        }
        Some(match stem.chars().last()? {
            'p' | 'k' | 'f' | 'θ' | 'ʃ' | 's' | 'ʧ' => format!("{stem}t"),
            'd' | 't' => format!("{stem}{reduced}d"),
            _ => format!("{stem}d"),
        })
    }

    fn spell(&self, word: &str) -> String {
        word.chars()
            .filter(char::is_ascii_alphabetic)
            .filter_map(|c| self.lookup(&c.to_ascii_uppercase().to_string(), false))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn word(&self, word: &str, next_vowel: Option<bool>) -> String {
        let lower = word.to_ascii_lowercase();

        match lower.as_str() {
            "a" => return "ɐ".into(),
            "an" => return "ɐn".into(),
            "i" => return "ˌI".into(),
            "the" => {
                return if next_vowel == Some(true) {
                    "ði"
                } else {
                    "ðə"
                }
                .into();
            }
            "to" if next_vowel.is_some() => {
                return if next_vowel == Some(true) {
                    "tʊ"
                } else {
                    "tə"
                }
                .into();
            }
            _ => {}
        }
        if let Some(known) = self.lookup(word, next_vowel.is_none()) {
            return known.to_owned();
        }

        let acronym = word.len() > 1 && word.chars().all(|c| c.is_ascii_uppercase());

        self.inflected(&lower)
            .or_else(|| guess(word).filter(|_| !acronym))
            .unwrap_or_else(|| self.spell(word))
    }

    fn pronounce(&self, token: &str, next_vowel: Option<bool>) -> String {
        let clean: String = token
            .nfd()
            .filter(|&c| !is_combining_mark(c))
            .map(|c| if c == '’' { '\'' } else { c })
            .collect();
        let lower = clean.to_ascii_lowercase();

        let expanded = if clean.bytes().any(|b| b.is_ascii_digit()) {
            numbers::expand(&clean)
        } else if let Some(words) = abbreviation(&lower) {
            words.to_owned()
        } else if clean.contains('.') {
            return self.spell(&clean);
        } else {
            clean
        };
        expanded
            .split_whitespace()
            .map(|word| self.word(word, next_vowel))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(super) fn units(&self, text: &str) -> Vec<Unit> {
        let tokens: Vec<_> = TOKENS
            .find_iter(text)
            .filter(|m| !m.as_str().trim().is_empty())
            .collect();
        let mut next_vowel = None;
        let mut units = Vec::new();

        for (i, m) in tokens.iter().enumerate().rev() {
            let token = m.as_str();
            let space = i > 0 && m.start() > tokens[i - 1].end();
            let (span, phones) = if let Some(symbol) = punctuation(token) {
                next_vowel = None;
                (None, symbol.to_owned())
            } else {
                let phones = self.pronounce(token, next_vowel);

                if phones.is_empty() {
                    continue;
                }
                next_vowel = phones
                    .trim_start_matches(['ˈ', 'ˌ'])
                    .chars()
                    .next()
                    .map(|c| "AIQOWYaiuæɑɒɔəɛɜɪʊʌᵻɐ".contains(c));
                (Some(m.range()), phones)
            };

            units.push(Unit {
                text: span,
                phones,
                space,
            });
        }
        units.reverse();
        units
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::Lexicon;

    fn fixture() -> Lexicon {
        let gold = serde_json::from_str(
            r#"{
            "don't":"dˈOnt", "forty":"fˈɔɹɾi", "two":"tˈu", "doctor":"dˈɑktəɹ",
            "X":"ˈɛks", "Q":"kjˈu", "Z":"zˈi", "cat":"kˈæt", "apple":"ˈæpᵊl",
            "book": "bˈʊk", "jump":"ʤˈʌmp", "go":{"DEFAULT":"ɡO","None":"ɡˈO"}
        }"#,
        )
        .unwrap();
        let silver = HashMap::from([
            ("cat".into(), "wrong".into()),
            ("cafe".into(), "kæfˈA".into()),
        ]);
        Lexicon {
            gold,
            silver,
            british: false,
        }
    }

    #[test]
    fn contractions_unknown_names_and_expansions_keep_their_source_bytes() {
        let text = "Dr. Xqz, don’t go 42.";
        let units = fixture().units(text);

        let words: Vec<_> = units
            .iter()
            .filter_map(|unit| Some((&text[unit.text.clone()?], unit.phones.as_str())))
            .collect();

        assert_eq!(
            words,
            [
                ("Dr.", "dˈɑktəɹ"),
                ("Xqz", "ˈɛks kjˈu zˈi"),
                ("don’t", "dˈOnt"),
                ("go", "ɡO"),
                ("42", "fˈɔɹɾi tˈu"),
            ]
        );
    }

    #[test]
    fn gold_precedes_silver_and_context_selects_weak_forms() {
        let lexicon = fixture();
        let units = lexicon.units("The cat jumped. The apple, café, books go.");
        let phones = units.iter().map(|u| u.phones.as_str()).collect::<Vec<_>>();

        assert_eq!(
            phones,
            [
                "ðə",
                "kˈæt",
                "ʤˈʌmpt",
                ".",
                "ði",
                "ˈæpᵊl",
                ",",
                "kæfˈA",
                ",",
                "bˈʊks",
                "ɡˈO",
                "."
            ]
        );
    }
}
