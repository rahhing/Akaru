use std::{ops::Range, time::Duration};

use crate::{Script, SpeechChunk, WordTiming};

const QUIET_POWER: f32 = 1.6e-5;
const FRAMES_PER_SECOND: usize = 100;
const LEAD: usize = 4;
const TAIL: usize = 8;
const LONGEST_PAUSE: usize = 34;
const ONSET: usize = 5;
const STRAY_GAP: usize = 18;
const STRAY_LENGTH: usize = 30;
const STRAY_SHARE: f32 = 0.06;
const HELD_LIMIT: f32 = 0.62;
const LAGS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fault {
    NoSpeech,
    TooShort { seconds: f32, least: f32 },
    TooLong { seconds: f32, most: f32 },
    HeldSound { seconds: f32 },
}

impl Fault {
    pub fn weight(self) -> f32 {
        match self {
            Self::NoSpeech => 100.0,
            Self::TooShort { seconds, least } => 10.0 * least / seconds.max(0.05),
            Self::TooLong { seconds, most } => 5.0 * seconds / most,
            Self::HeldSound { seconds } => seconds,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Expected {
    pub least: f32,
    pub usual: f32,
    pub most: f32,
}

impl Expected {
    pub fn of(script: &Script) -> Self {
        let syllables = script
            .text()
            .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
            .map(syllables)
            .sum::<usize>() as f32;
        let pauses = script
            .text()
            .chars()
            .filter(|c| matches!(c, ',' | '.' | '!' | '?' | ':' | ';' | '、' | '。'))
            .count() as f32;

        let usual = 0.25 + syllables * 0.21 + pauses * 0.18;

        Self {
            least: syllables * 0.085,
            usual,
            most: 0.9 + syllables * 0.34 + pauses * 0.45,
        }
    }
}

fn syllables(word: &str) -> usize {
    if word.is_empty() {
        return 0;
    }

    let foreign = word
        .chars()
        .filter(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'))
        .count();

    if foreign > 0 {
        return foreign;
    }
    if word.len() > 1 && word.chars().all(|c| c.is_ascii_uppercase()) {
        return word.len();
    }

    let lower = word.to_lowercase();
    let stem = lower.strip_suffix('e').unwrap_or(&lower);
    let vowel = |c: char| "aeiouyаеёиоуыэюя".contains(c);
    let mut count = 0;
    let mut inside = false;

    for letter in stem.chars() {
        if vowel(letter) && !inside {
            count += 1;
        }
        inside = vowel(letter);
    }
    count.max(1)
}

fn hop(rate: u32) -> usize {
    (rate as usize / FRAMES_PER_SECOND).max(1)
}

fn loud(samples: &[f32], rate: u32) -> Vec<bool> {
    samples
        .chunks(hop(rate))
        .map(|frame| frame.iter().map(|x| x * x).sum::<f32>() > QUIET_POWER * frame.len() as f32)
        .collect()
}

fn spans(loud: &[bool]) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = Vec::new();

    for (index, _) in loud.iter().enumerate().filter(|(_, loud)| **loud) {
        match spans.last_mut() {
            Some(span) if span.end == index => span.end += 1,
            _ => spans.push(index..index + 1),
        }
    }
    spans
}

pub(crate) fn tidy(samples: &[f32], rate: u32, finished: bool) -> Vec<f32> {
    let hop = hop(rate);
    let loud = loud(samples, rate);
    let mut spans = spans(&loud);
    let part = |range: Range<usize>| {
        &samples[(range.start * hop).min(samples.len())..(range.end * hop).min(samples.len())]
    };

    if finished {
        drop_stray_end(&mut spans, samples, hop);
    }

    let Some(first) = spans.first() else {
        return Vec::new();
    };
    let mut out = part(first.start.saturating_sub(LEAD)..first.start).to_vec();

    for (index, span) in spans.iter().enumerate() {
        if index > 0 {
            let gap = spans[index - 1].end..span.start;

            if gap.len() > LONGEST_PAUSE {
                out.extend_from_slice(part(gap.start..gap.start + LONGEST_PAUSE - ONSET));
                out.extend_from_slice(part(gap.end - ONSET..gap.end));
            } else {
                out.extend_from_slice(part(gap));
            }
        }
        out.extend_from_slice(part(span.clone()));
    }

    if finished {
        let end = spans.last().map_or(0, |span| span.end);
        let start = out.len();

        out.extend_from_slice(part(end..(end + TAIL).min(loud.len())));

        let length = out.len() - start;

        for (index, sample) in out[start..].iter_mut().enumerate() {
            *sample *= 1.0 - index as f32 / length as f32;
        }
    }
    out
}

pub(crate) fn trim_edges(chunk: &mut SpeechChunk) {
    let hop = hop(chunk.sample_rate);
    let spans = spans(&loud(&chunk.samples, chunk.sample_rate));
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        return;
    };

    let start = first.start.saturating_sub(LEAD) * hop;
    let end = ((last.end + TAIL) * hop).min(chunk.samples.len());
    let time =
        |samples: usize| Duration::from_secs_f64(samples as f64 / f64::from(chunk.sample_rate));

    let (skipped, length) = (time(start), time(end - start));

    for word in &mut chunk.words {
        word.start = word.start.saturating_sub(skipped).min(length);
        word.end = word.end.saturating_sub(skipped).min(length);
    }
    chunk.samples.truncate(end);
    chunk.samples.drain(..start);
}

pub(crate) fn last_loud(
    samples: &[f32],
    rate: u32,
    range: Range<usize>,
    shortest_gap: Duration,
) -> usize {
    let hop = hop(rate);
    let Some(part) = samples.get(range.clone()) else {
        return range.end;
    };

    let end = loud(part, rate)
        .iter()
        .rposition(|loud| *loud)
        .map_or(range.end, |frame| {
            (range.start + (frame + 1) * hop).min(range.end)
        });
    let gap = Duration::from_secs_f64((range.end - end) as f64 / f64::from(rate));

    if gap < shortest_gap { range.end } else { end }
}

fn energy(samples: &[f32], span: &Range<usize>, hop: usize) -> f32 {
    samples[span.start * hop..(span.end * hop).min(samples.len())]
        .iter()
        .map(|x| x * x)
        .sum()
}

fn drop_stray_end(spans: &mut Vec<Range<usize>>, samples: &[f32], hop: usize) {
    while spans.len() > 1 {
        let mut start = spans.len() - 1;

        while start > 0 && spans[start].start - spans[start - 1].end < STRAY_GAP {
            start -= 1;
        }
        if start == 0 {
            return;
        }

        let length = spans[spans.len() - 1].end - spans[start].start;
        let stray = spans[start..]
            .iter()
            .map(|span| energy(samples, span, hop))
            .sum::<f32>()
            / length as f32;
        let speech = spans[..start]
            .iter()
            .map(|span| energy(samples, span, hop))
            .sum::<f32>()
            / spans[..start].iter().map(Range::len).sum::<usize>() as f32;

        if length > STRAY_LENGTH || stray > speech * STRAY_SHARE {
            return;
        }
        spans.truncate(start);
    }
}

fn shape(window: &[f32], rate: usize) -> Option<[f32; LAGS]> {
    let correlate = |lag: usize| {
        window[lag..]
            .iter()
            .zip(window)
            .map(|(a, b)| a * b)
            .sum::<f32>()
    };
    let power = correlate(0);

    if power < QUIET_POWER * window.len() as f32 * 4.0 {
        return None;
    }

    let voiced = (rate / 420..rate / 65).any(|lag| {
        let share = (window.len() - lag) as f32 / window.len() as f32;

        correlate(lag) > power * share * 0.55
    });

    voiced.then(|| std::array::from_fn(|lag| correlate(lag + 1) / power))
}

pub(crate) fn longest_held(samples: &[f32], rate: u32) -> f32 {
    let step = (rate / 6000).max(1) as usize;
    let reduced = samples
        .chunks_exact(step)
        .map(|group| group.iter().sum::<f32>() / step as f32)
        .collect::<Vec<_>>();
    let rate = rate as usize / step;
    let hop = rate / 50;
    let window = rate / 25;
    let mut longest = 0;
    let mut length = 0;
    let mut steady = [0.0; LAGS];

    for frame in reduced.windows(window).step_by(hop) {
        let Some(shape) = shape(frame, rate) else {
            length = 0;
            continue;
        };
        let distance = shape
            .iter()
            .zip(steady)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            .sqrt();

        if length == 0 || distance > 0.42 {
            steady = shape;
            length = 1;
        } else {
            for (kept, value) in steady.iter_mut().zip(shape) {
                *kept += (value - *kept) * 0.12;
            }
            length += 1;
        }
        longest = longest.max(length);
    }
    longest as f32 / 50.0
}

pub(crate) fn fault(
    tidied: &[f32],
    rate: u32,
    expected: Expected,
    finished: bool,
) -> Option<Fault> {
    let seconds = tidied.len() as f32 / rate as f32;

    if seconds > expected.most {
        return Some(Fault::TooLong {
            seconds,
            most: expected.most,
        });
    }

    let held = longest_held(tidied, rate);

    if held > HELD_LIMIT {
        return Some(Fault::HeldSound { seconds: held });
    }
    if !finished {
        return None;
    }
    if tidied.is_empty() {
        return Some(Fault::NoSpeech);
    }
    (seconds < expected.least).then_some(Fault::TooShort {
        seconds,
        least: expected.least,
    })
}

pub(crate) fn timings(
    script: &Script,
    samples: &[f32],
    rate: u32,
    seconds: Option<f64>,
) -> Vec<WordTiming> {
    let words = script.words();
    let total = words.iter().map(|(_, weight)| weight).sum::<usize>().max(1);
    let mut clock = loud(samples, rate)
        .iter()
        .enumerate()
        .filter(|(_, loud)| **loud)
        .map(|(index, _)| index as f64 / FRAMES_PER_SECOND as f64)
        .collect::<Vec<_>>();

    if let Some(seconds) = seconds {
        let mut next = samples.len() as f64 / f64::from(rate);

        while next < seconds {
            clock.push(next);
            next += 1.0 / FRAMES_PER_SECOND as f64;
        }
    }

    let end = clock.last().map_or(0.0, |last| last + 0.01);
    let time = |weight: usize| {
        let place = weight as f64 / total as f64 * clock.len() as f64;
        let seconds = clock.get(place as usize).copied().unwrap_or(end);

        Duration::from_secs_f64(seconds)
    };
    let mut spoken = 0;

    words
        .into_iter()
        .map(|(text, weight)| {
            let start = time(spoken);

            spoken += weight;
            WordTiming {
                text,
                start,
                end: time(spoken).max(start),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::TAU, time::Duration};

    use super::{Expected, Fault, fault, longest_held, tidy, timings, trim_edges};
    use crate::{Script, SpeechChunk, WordTiming};

    const RATE: u32 = 24_000;

    fn tone(seconds: f32, frequency: f32, level: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| {
                let phase = i as f32 / RATE as f32 * TAU * frequency;

                level * (phase.sin() + 0.5 * (phase * 3.0).sin())
            })
            .collect()
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * RATE as f32) as usize]
    }

    fn talk(seconds: f32) -> Vec<f32> {
        (0..(seconds * 10.0) as usize)
            .flat_map(|i| {
                tone(
                    0.1,
                    110.0 + (i % 5) as f32 * 40.0 + (i % 3) as f32 * 170.0,
                    0.2,
                )
            })
            .collect()
    }

    #[test]
    fn long_gaps_shrink_short_gaps_stay_and_edges_are_trimmed() {
        let samples = [
            silence(0.5),
            tone(0.5, 150.0, 0.2),
            silence(0.2),
            tone(0.5, 150.0, 0.2),
            silence(1.5),
            tone(0.5, 150.0, 0.2),
            silence(2.0),
        ]
        .concat();

        let seconds = tidy(&samples, RATE, true).len() as f32 / RATE as f32;

        assert!(
            (seconds - (0.04 + 1.5 + 0.2 + 0.34 + 0.08)).abs() < 0.03,
            "{seconds}"
        );
        assert!(tidy(&silence(1.0), RATE, true).is_empty());
    }

    #[test]
    fn an_unfinished_line_is_always_the_start_of_the_finished_one() {
        let samples = [
            silence(0.2),
            talk(1.0),
            silence(0.8),
            talk(1.0),
            silence(0.6),
        ]
        .concat();
        let whole = tidy(&samples, RATE, true);

        for frames in 1..samples.len() / 1920 {
            let early = tidy(&samples[..frames * 1920], RATE, false);

            assert!(whole.starts_with(&early), "{frames}");
        }
    }

    #[test]
    fn a_faint_sound_after_the_last_word_is_cut_but_a_quiet_last_word_is_kept() {
        let speech = [talk(1.5), silence(0.3)].concat();
        let breath = [speech.clone(), tone(0.2, 180.0, 0.02), silence(0.3)].concat();
        let word = [speech, tone(0.2, 180.0, 0.12), silence(0.3)].concat();

        let trimmed = tidy(&breath, RATE, true).len() as f32 / RATE as f32;
        let kept = tidy(&word, RATE, true).len() as f32 / RATE as f32;

        assert!(trimmed < 1.65, "{trimmed}");
        assert!(kept > 1.95, "{kept}");
    }

    #[test]
    fn held_sounds_are_measured_and_speech_like_changes_are_not() {
        let held = longest_held(&[talk(0.5), tone(1.2, 200.0, 0.2)].concat(), RATE);
        let talked = longest_held(&talk(3.0), RATE);

        assert!((1.0..1.4).contains(&held), "{held}");
        assert!(talked < 0.3, "{talked}");
    }

    #[test]
    fn broken_lines_are_named_and_good_ones_pass() {
        let script = Script::new("The river flowed quietly beneath the bridge.", &[]);
        let expected = Expected::of(&script);

        assert!(expected.least < expected.usual && expected.usual < expected.most);
        assert_eq!(fault(&talk(2.6), RATE, expected, true), None);
        assert_eq!(fault(&[], RATE, expected, true), Some(Fault::NoSpeech));
        assert_eq!(fault(&[], RATE, expected, false), None);
        assert!(matches!(
            fault(&talk(0.4), RATE, expected, true),
            Some(Fault::TooShort { .. })
        ));
        assert!(matches!(
            fault(&talk(12.0), RATE, expected, false),
            Some(Fault::TooLong { .. })
        ));
        assert!(matches!(
            fault(
                &[talk(1.0), tone(1.0, 170.0, 0.2)].concat(),
                RATE,
                expected,
                false
            ),
            Some(Fault::HeldSound { .. })
        ));
    }

    #[test]
    fn silence_around_a_line_goes_and_its_words_move_along() {
        let time = Duration::from_millis;
        let mut chunk = SpeechChunk {
            samples: [silence(0.5), talk(1.0), silence(0.6)].concat(),
            sample_rate: RATE,
            words: vec![WordTiming {
                text: 0..4,
                start: time(500),
                end: time(2100),
            }],
        };

        trim_edges(&mut chunk);

        let seconds = chunk.samples.len() as f32 / RATE as f32;

        assert!((seconds - 1.12).abs() < 0.03, "{seconds}");
        assert_eq!(chunk.words[0].start, time(40));
        assert!((chunk.words[0].end.as_secs_f32() - seconds).abs() < 1e-3);
    }

    #[test]
    fn words_share_the_spoken_time_and_skip_the_pauses() {
        let source = "One. Four";
        let script = Script::new(source, &[]);
        let samples = [talk(0.3), silence(0.3), talk(0.4)].concat();

        let words = timings(&script, &samples, RATE, None);

        assert_eq!(&source[words[0].text.clone()], "One");
        assert_eq!(&source[words[1].text.clone()], "Four");
        assert!(words[0].start.is_zero());
        assert!((words[1].start.as_secs_f32() - 0.6).abs() < 0.03);
        assert!((words[1].end.as_secs_f32() - 1.0).abs() < 0.03);
    }
}
