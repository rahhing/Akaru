use std::{ops::Range, time::Duration};

use crate::{Script, WordTiming, delivery};

const SHORTEST_GAP: Duration = Duration::from_millis(150);
const LIKELY: std::ops::RangeInclusive<f64> = 0.66..=1.5;
const FEW_WORDS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceMark {
    pub text: Range<usize>,
    pub sample: usize,
}

pub fn marks_from_android(told: &[[i32; 3]], units: usize) -> Vec<DeviceMark> {
    let read = |[start, end, sample]: [i32; 3]| {
        let start = usize::try_from(start).ok()?;
        let end = usize::try_from(end).ok()?;
        let sample = usize::try_from(sample).ok()?;

        (start < end && end <= units).then_some(DeviceMark {
            text: start..end,
            sample,
        })
    };
    let as_spoken_into_a_file = told
        .iter()
        .map(|&[sample, start, end]| read([start, end, sample]))
        .collect::<Option<Vec<_>>>();
    let as_described = || told.iter().copied().map(read).collect::<Option<Vec<_>>>();

    as_spoken_into_a_file
        .or_else(as_described)
        .unwrap_or_default()
}

pub(super) fn words(
    source: &str,
    script: &Script,
    marks: &[DeviceMark],
    samples: &[f32],
    rate: u32,
) -> Vec<WordTiming> {
    told(source, script, marks, samples, rate)
        .unwrap_or_else(|| delivery::timings(script, samples, rate, None))
}

fn told(
    source: &str,
    script: &Script,
    marks: &[DeviceMark],
    samples: &[f32],
    rate: u32,
) -> Option<Vec<WordTiming>> {
    let places = Places::of(script.text());
    let time = |sample: usize| Duration::from_secs_f64(sample as f64 / f64::from(rate));
    let mut starts = Vec::<(Range<usize>, usize)>::new();

    for mark in marks {
        let spoken = places.bytes(&mark.text)?;
        let Some(printed) = script.printed(source, spoken) else {
            continue;
        };

        match starts.last_mut() {
            Some((last, _)) if last.end > printed.start => last.end = last.end.max(printed.end),
            _ => starts.push((printed, mark.sample)),
        }
    }

    let in_order = starts.is_sorted_by(|(_, a), (_, b)| a <= b);
    let ends = starts
        .iter()
        .skip(1)
        .map(|(_, sample)| *sample)
        .chain([samples.len()]);
    let words = starts
        .iter()
        .zip(ends)
        .map(|((text, start), end)| WordTiming {
            text: text.clone(),
            start: time(*start),
            end: time(delivery::last_loud(
                samples,
                rate,
                *start..end,
                SHORTEST_GAP,
            )),
        })
        .collect::<Vec<_>>();

    (in_order && fits(script, &words, samples, rate)).then_some(words)
}

fn fits(script: &Script, words: &[WordTiming], samples: &[f32], rate: u32) -> bool {
    let guessed = delivery::timings(script, samples, rate, None);
    let (Some(told), Some(guess)) = (words.last(), guessed.last()) else {
        return false;
    };
    let length = Duration::from_secs_f64(samples.len() as f64 / f64::from(rate));

    if told.start >= length || words.len() * 2 < guessed.len() {
        return false;
    }

    guessed.len() < FEW_WORDS
        || LIKELY.contains(&(told.start.as_secs_f64() / guess.start.as_secs_f64()))
}

struct Places(Vec<usize>);

impl Places {
    fn of(text: &str) -> Self {
        let mut places = Vec::with_capacity(text.len() + 1);

        for (byte, letter) in text.char_indices() {
            places.extend(std::iter::repeat_n(byte, letter.len_utf16()));
        }
        places.push(text.len());

        Self(places)
    }

    fn bytes(&self, units: &Range<usize>) -> Option<Range<usize>> {
        Some(*self.0.get(units.start)?..*self.0.get(units.end)?)
    }
}
