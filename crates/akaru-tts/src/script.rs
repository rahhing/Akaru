pub(crate) mod numbers;
mod rules;
#[cfg(test)]
mod tests;
mod words;

use std::ops::Range;

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Correction {
    pub written: String,
    pub spoken: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Japanese,
    Chinese,
    Korean,
    Russian,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Japanese => "ja",
            Self::Chinese => "zh",
            Self::Korean => "ko",
            Self::Russian => "ru",
        }
    }

    pub fn of(text: &str) -> Self {
        let mut counts = [0usize; 5];

        for character in text.chars() {
            match character {
                '\u{3040}'..='\u{30ff}' => counts[1] += 3,
                '\u{4e00}'..='\u{9fff}' => counts[2] += 1,
                '\u{ac00}'..='\u{d7af}' => counts[3] += 1,
                '\u{0400}'..='\u{04ff}' => counts[4] += 1,
                _ if character.is_alphabetic() => counts[0] += 1,
                _ => {}
            }
        }

        let foreign = counts[1..].iter().sum::<usize>();

        if foreign == 0 || counts[0] > foreign * 3 {
            return Self::English;
        }
        if counts[1] > 0 {
            return Self::Japanese;
        }
        match (counts[2], counts[3], counts[4]) {
            (chinese, korean, russian) if chinese >= korean && chinese >= russian => Self::Chinese,
            (_, korean, russian) if korean >= russian => Self::Korean,
            _ => Self::Russian,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    source: Range<usize>,
    spoken: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    text: String,
    pieces: Vec<Piece>,
    pub language: Language,
    in_english: bool,
}

impl Script {
    pub fn new(source: &str, corrections: &[Correction]) -> Self {
        Self::write(
            source,
            corrections,
            Language::of(source) == Language::English,
        )
    }

    pub fn in_another_language(source: &str, corrections: &[Correction]) -> Self {
        Self::write(source, corrections, false)
    }

    fn write(source: &str, corrections: &[Correction], in_english: bool) -> Self {
        let mut script = Self {
            text: String::with_capacity(source.len() + 16),
            pieces: Vec::new(),
            language: Language::of(source),
            in_english,
        };

        rules::write(&mut script, source, corrections);
        script.finish();
        script
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_silent(&self) -> bool {
        !self.text.chars().any(char::is_alphanumeric)
    }

    pub fn source(&self, spoken: Range<usize>) -> Option<Range<usize>> {
        self.pieces
            .iter()
            .filter(|piece| piece.spoken.start < spoken.end && spoken.start < piece.spoken.end)
            .map(|piece| piece.source.clone())
            .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
    }

    pub(crate) fn printed(&self, source: &str, spoken: Range<usize>) -> Option<Range<usize>> {
        self.pieces
            .iter()
            .filter(|piece| piece.spoken.start < spoken.end && spoken.start < piece.spoken.end)
            .map(|piece| {
                if source.get(piece.source.clone()) != self.text.get(piece.spoken.clone()) {
                    return piece.source.clone();
                }

                let start = spoken.start.max(piece.spoken.start) - piece.spoken.start;
                let end = spoken.end.min(piece.spoken.end) - piece.spoken.start;

                piece.source.start + start..piece.source.start + end
            })
            .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
    }

    fn say(&mut self, source: Range<usize>, words: &str) {
        let words = words.trim();

        if words.is_empty() {
            return;
        }

        let start = self.text.len();

        self.text.push_str(words);
        self.pieces.push(Piece {
            source,
            spoken: start..self.text.len(),
        });
    }

    fn space(&mut self) {
        let opens = |c: char| c == ' ' || c == '“' || c == '(';

        if !self.text.is_empty() && !self.text.ends_with(opens) {
            self.text.push(' ');
        }
    }

    fn mark(&mut self, mark: char) {
        let kept = self.text.trim_end().len();
        let Some(last) = self.text[..kept].chars().next_back() else {
            return;
        };

        if matches!(last, '“' | '(') {
            return;
        }
        self.text.truncate(kept);

        let strength = |c| match c {
            ',' => 1,
            ';' | ':' => 2,
            '.' => 3,
            '!' => 4,
            '?' => 5,
            _ => 0,
        };

        if strength(last) == 0 {
            self.text.push(mark);
        } else if strength(mark) > strength(last) {
            self.text.pop();
            self.text.push(mark);
        }
    }

    fn open(&mut self, mark: char) {
        self.space();
        self.text.push(mark);
    }

    fn close(&mut self, mark: char, opening: char) {
        let kept = self.text.trim_end().len();

        self.text.truncate(kept);
        if self.text.ends_with(opening) {
            self.text.pop();
        } else if self.text.contains(opening) {
            self.text.push(mark);
        }
    }

    fn finish(&mut self) {
        let kept = self.text.trim_end().len();

        self.text.truncate(kept);

        let body = self.text.trim_end_matches(['”', ')']).len();
        let closing = self.text.split_off(body);

        match self.text.chars().next_back() {
            Some(',' | ';' | ':') => {
                self.text.pop();
                self.text.push('.');
            }
            Some('.' | '!' | '?' | '。' | '！' | '？') | None => {}
            Some(_) => self.text.push('.'),
        }
        self.text.push_str(&closing);

        if self.is_silent() {
            self.text.clear();
            self.pieces.clear();
        }
    }

    pub(crate) fn words(&self) -> Vec<(Range<usize>, usize)> {
        let mut words: Vec<(Range<usize>, usize)> = Vec::new();

        for (index, word) in self.text.unicode_word_indices() {
            let Some(source) = self.source(index..index + word.len()) else {
                continue;
            };
            let weight = word.chars().count();

            match words.last_mut() {
                Some((last, total)) if last.end > source.start => {
                    last.end = last.end.max(source.end);
                    *total += weight;
                }
                _ => words.push((source, weight)),
            }
        }
        words
    }
}
