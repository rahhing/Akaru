use std::{collections::HashMap, fs, path::Path};

use fancy_regex::Regex;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use super::{Error, read_config};

const PATTERN: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";

#[derive(Deserialize)]
struct AddedToken {
    content: String,
}

#[derive(Deserialize)]
struct TokenizerConfig {
    added_tokens_decoder: HashMap<u32, AddedToken>,
}

pub(super) struct Tokenizer {
    bytes: [u32; 256],
    pairs: HashMap<(u32, u32), u32>,
    special: HashMap<String, u32>,
    special_pattern: Regex,
    pieces: Regex,
}

impl Tokenizer {
    pub fn load(directory: &Path) -> Result<Self, Error> {
        let vocab: HashMap<String, u32> = read_config(directory, "vocab.json")?;
        let config: TokenizerConfig = read_config(directory, "tokenizer_config.json")?;
        let merges = fs::read_to_string(directory.join("merges.txt"))?;
        let mut pairs = HashMap::with_capacity(vocab.len());

        for (index, line) in merges.lines().enumerate() {
            let error = || Error::Merge { line: index + 1 };
            let (left, right) = line.split_once(' ').ok_or_else(error)?;
            let id = index as u32 + 256;

            if vocab.get(&format!("{left}{right}")) != Some(&id) {
                return Err(error());
            }

            pairs.insert(
                (
                    *vocab.get(left).ok_or_else(error)?,
                    *vocab.get(right).ok_or_else(error)?,
                ),
                id,
            );
        }

        let special = config
            .added_tokens_decoder
            .into_iter()
            .map(|(id, token)| (token.content, id))
            .collect();

        Self::new(pairs, special)
    }

    fn new(pairs: HashMap<(u32, u32), u32>, special: HashMap<String, u32>) -> Result<Self, Error> {
        let mut bytes = [0; 256];
        let printable = |b: &u8| matches!(b, 33..=126 | 161..=172 | 174..=255);
        let alphabet = (0..=255)
            .filter(printable)
            .chain((0..=255).filter(|b| !printable(b)));

        for (id, byte) in alphabet.enumerate() {
            bytes[byte as usize] = id as u32;
        }

        Ok(Self {
            bytes,
            pairs,
            special,
            special_pattern: Regex::new(r"<[^<>\s]+>")?,
            pieces: Regex::new(PATTERN)?,
        })
    }

    pub fn encode(&self, text: &str) -> Result<Vec<u32>, Error> {
        let mut ids = Vec::new();
        let mut start = 0;

        for token in self.special_pattern.find_iter(text) {
            let token = token?;

            if let Some(id) = self.special.get(token.as_str()) {
                self.encode_text(&text[start..token.start()], &mut ids)?;
                ids.push(*id);
                start = token.end();
            }
        }

        self.encode_text(&text[start..], &mut ids)?;
        Ok(ids)
    }

    fn encode_text(&self, text: &str, ids: &mut Vec<u32>) -> Result<(), Error> {
        let normalized = text.nfc().collect::<String>();

        for piece in self.pieces.find_iter(&normalized) {
            let start = ids.len();

            ids.extend(
                piece?
                    .as_str()
                    .bytes()
                    .map(|byte| self.bytes[byte as usize]),
            );

            while let Some((id, index)) = ids[start..]
                .windows(2)
                .enumerate()
                .filter_map(|(i, pair)| self.pairs.get(&(pair[0], pair[1])).map(|id| (*id, i)))
                .min()
            {
                ids[start + index] = id;
                ids.remove(start + index + 1);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn check_reference(tokenizer: &Tokenizer) {
    for (text, expected) in [
        ("Hello, world!", &[9707, 11, 1879, 0][..]),
        (
            "We're reading 2026.\n",
            &[1654, 2299, 5290, 220, 17, 15, 17, 21, 624],
        ),
        ("你好，世界！", &[108386, 3837, 99489, 6313]),
        ("こんにちは世界", &[89015, 99489]),
        ("Cafe\u{301} 🐈", &[34, 2577, 963, 11162, 238, 230]),
        ("<|im_start|>assistant\n", &[151644, 77091, 198]),
    ] {
        assert_eq!(tokenizer.encode(text).unwrap(), expected, "{text}");
    }
}

#[test]
fn matches_qwen2_tokenizer_fast() {
    let merges = include_str!("test_merges.json");
    let pairs = serde_json::from_str::<Vec<(u32, u32, u32)>>(merges)
        .unwrap()
        .into_iter()
        .map(|(left, right, id)| ((left, right), id))
        .collect();
    let special = HashMap::from([("<|im_start|>".to_owned(), 151644)]);

    let tokenizer = Tokenizer::new(pairs, special).unwrap();

    check_reference(&tokenizer);
}
