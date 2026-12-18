use std::{collections::HashMap, ops::Range, time::Duration};

use serde::Deserialize;

use super::{Error, FRAMES_PER_SECOND, MAX_PHONEMES, english::Unit};
use crate::WordTiming;

const LEADING_FRAME_OFFSET: usize = 3;
const FRAME: Duration = Duration::from_millis(1000 / FRAMES_PER_SECOND as u64);

#[derive(Deserialize)]
pub(super) struct Config {
    pub(super) vocab: HashMap<char, u32>,
}

struct Word {
    text: Range<usize>,
    tokens: Range<usize>,
}

pub(super) struct Segment {
    pub(super) ids: Vec<u32>,
    words: Vec<Word>,
    spaces: Vec<usize>,
}

impl Segment {
    fn new() -> Self {
        Self {
            ids: vec![0],
            words: Vec::new(),
            spaces: Vec::new(),
        }
    }

    fn finish(mut self, segments: &mut Vec<Self>) {
        if !self.words.is_empty() {
            self.ids.push(0);
            segments.push(self);
        }
    }

    pub(super) fn align(
        &self,
        durations: &[usize],
        offset: Duration,
        timings: &mut Vec<WordTiming>,
    ) {
        let mut positions = Vec::with_capacity(durations.len() + 1);
        let leading = durations[0].saturating_sub(LEADING_FRAME_OFFSET);
        let mut cursor = offset + FRAME * leading as u32;

        positions.extend([offset, cursor]);
        for &count in &durations[1..] {
            cursor += FRAME * count as u32;
            positions.push(cursor);
        }
        for &space in &self.spaces {
            let midpoint = positions[space] + FRAME * durations[space] as u32 / 2;

            positions[space] = midpoint;
            positions[space + 1] = midpoint;
        }
        for word in &self.words {
            let end = positions[word.tokens.end];
            if let Some(previous) = timings.last_mut()
                && previous.text == word.text
            {
                previous.end = end;
            } else {
                timings.push(WordTiming {
                    text: word.text.clone(),
                    start: positions[word.tokens.start],
                    end,
                });
            }
        }
    }
}

impl Config {
    fn id(&self, phone: char) -> Result<u32, Error> {
        self.vocab
            .get(&phone)
            .copied()
            .ok_or(Error::Phoneme { phone })
    }

    pub(super) fn segments(&self, units: Vec<Unit>, speed: f32) -> Result<Vec<Segment>, Error> {
        let limit = (speed * 320.0).clamp(64.0, MAX_PHONEMES as f32) as usize;
        let mut segments = Vec::new();
        let mut segment = Segment::new();

        for unit in units {
            let length = unit.phones.chars().count();

            if segment.ids.len() - 1 + usize::from(unit.space) + length > limit {
                segment.finish(&mut segments);
                segment = Segment::new();
            }
            if unit.space && segment.ids.len() > 1 {
                segment.spaces.push(segment.ids.len());
                segment.ids.push(self.id(' ')?);
            }

            let mut start = segment.ids.len();

            for phone in unit.phones.chars() {
                if segment.ids.len() > limit {
                    if let Some(text) = &unit.text {
                        segment.words.push(Word {
                            text: text.clone(),
                            tokens: start..segment.ids.len(),
                        });
                    }
                    segment.finish(&mut segments);
                    segment = Segment::new();
                    start = 1;
                }
                segment.ids.push(self.id(phone)?);
            }
            if let Some(text) = unit.text {
                segment.words.push(Word {
                    text,
                    tokens: start..segment.ids.len(),
                });
            } else if matches!(unit.phones.as_str(), "." | "!" | "?" | "…")
                && segment.ids.len() > limit / 2
            {
                segment.finish(&mut segments);
                segment = Segment::new();
            }
        }
        segment.finish(&mut segments);
        Ok(segments)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Duration};

    use super::{Config, Unit};

    #[test]
    fn times_adjust_leading_silence_and_split_spaces_after_punctuation() {
        let config = Config {
            vocab: HashMap::from([('a', 1), (' ', 16), (',', 3)]),
        };
        let units = vec![
            Unit {
                text: Some(0..3),
                phones: "aa".into(),
                space: false,
            },
            Unit {
                text: None,
                phones: ",".into(),
                space: false,
            },
            Unit {
                text: Some(5..8),
                phones: "a".into(),
                space: true,
            },
        ];

        let segments = config.segments(units, 1.0).unwrap();
        let mut words = Vec::new();

        segments[0].align(&[5, 3, 4, 5, 1, 2, 1], Duration::from_secs(1), &mut words);

        assert_eq!(segments[0].ids, [0, 1, 1, 3, 16, 1, 0]);
        assert_eq!(words[0].text, 0..3);
        assert_eq!(words[0].start, Duration::from_millis(1050));
        assert_eq!(words[0].end, Duration::from_millis(1225));
        assert_eq!(words[1].text, 5..8);
        assert_eq!(words[1].start, Duration::from_micros(1_362_500));
        assert_eq!(words[1].end, Duration::from_millis(1425));
    }

    #[test]
    fn long_spelling_stays_one_word_across_bounded_model_windows() {
        let config = Config {
            vocab: HashMap::from([('x', 1)]),
        };
        let units = vec![Unit {
            text: Some(0..900),
            phones: "x".repeat(900),
            space: false,
        }];

        let segments = config.segments(units, 2.0).unwrap();
        let mut words = Vec::new();
        let mut offset = Duration::ZERO;

        for segment in &segments {
            segment.align(&vec![1; segment.ids.len()], offset, &mut words);
            offset += Duration::from_millis(25 * segment.ids.len() as u64);
        }

        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].ids.len(), 512);
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, 0..900);
        assert_eq!(words[0].end, offset - Duration::from_millis(50));
    }
}
