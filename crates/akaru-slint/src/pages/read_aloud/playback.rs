use std::{
    collections::VecDeque,
    future::Future,
    iter,
    ops::Range,
    pin::pin,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{
    App, Book, BookBlockKind, BookPosition, SpeechStream, TtsServiceError, TtsSettings,
};
use akaru_player::{PlaybackPhase, PlayerCommand};
use akaru_tts::{Correction, ModelId, SPEECH_RATE, SpeechChunk, SpeechRequest, WordTiming};
use tokio::{
    sync::{mpsc, watch},
    time::sleep,
};
use unicode_segmentation::UnicodeSegmentation;

use super::supply::{Ahead, Made, Place, Supply};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cursor {
    pub position: BookPosition,
    pub byte: usize,
}

#[derive(Clone, Debug)]
struct Sentence {
    cursor: Cursor,
    text: String,
    paragraph_end: bool,
}

impl Sentence {
    fn request(&self, settings: &TtsSettings, corrections: &Arc<[Correction]>) -> SpeechRequest {
        SpeechRequest {
            speed: settings.speed,
            corrections: corrections.clone(),
            ..SpeechRequest::new(self.text.clone(), settings.voice.clone())
        }
    }
}

fn first_sentence(text: &str) -> Option<&str> {
    let text = text.trim_start();

    for (offset, part) in text.split_sentence_bound_indices() {
        let end = offset + part.len();
        let sentence = text[..end].trim_end();
        let last = sentence.split_whitespace().next_back()?;

        if end == text.len()
            || !matches!(
                last,
                "Mr." | "Mrs." | "Ms." | "Dr." | "Prof." | "e.g." | "i.e."
            )
        {
            return Some(sentence);
        }
    }
    None
}

pub(super) fn sentence_at(
    book: &Book,
    position: BookPosition,
    offset: usize,
) -> Option<Range<usize>> {
    let block = book
        .spine
        .get(position.spine as usize)?
        .blocks
        .get(position.block as usize)?;

    if block.kind == BookBlockKind::Image || !block.text.is_char_boundary(offset) {
        return None;
    }

    let mut remaining = block.text.trim_start();
    loop {
        let sentence = first_sentence(remaining)?;
        let start = block.text.len() - remaining.len();

        let end = start + sentence.len();

        remaining = block.text[end..].trim_start();

        if remaining.is_empty() || offset < block.text.len() - remaining.len() {
            return Some(start..end);
        }
    }
}

struct Sentences {
    book: Arc<Book>,
    cursor: Cursor,
}

impl Iterator for Sentences {
    type Item = Sentence;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let position = self.cursor.position;
            let section = self.book.spine.get(position.spine as usize)?;

            let Some(block) = section.blocks.get(position.block as usize) else {
                self.cursor.position.spine += 1;
                self.cursor.position.block = 0;
                self.cursor.byte = 0;
                continue;
            };
            let remaining = block.text.get(self.cursor.byte..).unwrap_or_default();

            if block.kind != BookBlockKind::Image
                && let Some(text) = first_sentence(remaining)
            {
                let byte = self.cursor.byte + remaining.len() - remaining.trim_start().len();

                self.cursor.byte = byte + text.len();
                return Some(Sentence {
                    cursor: Cursor { position, byte },
                    text: text.to_owned(),
                    paragraph_end: block.text[self.cursor.byte..].trim().is_empty(),
                });
            }

            self.cursor.position.block += 1;
            self.cursor.byte = 0;
        }
    }
}

pub(super) fn adjacent(book: Arc<Book>, cursor: Cursor, direction: i32) -> Option<Cursor> {
    if direction >= 0 {
        return Sentences { book, cursor }
            .nth(direction as usize)
            .map(|s| s.cursor);
    }

    let mut position = cursor.position;
    loop {
        let section = book.spine.get(position.spine as usize)?;

        if let Some(block) = section.blocks.get(position.block as usize)
            && block.kind != BookBlockKind::Image
        {
            let end = if position == cursor.position {
                cursor.byte
            } else {
                block.text.len()
            };
            let mut remaining = block.text.get(..end)?;
            let mut previous = None;

            while let Some(sentence) = first_sentence(remaining) {
                let byte = end - remaining.trim_start().len();

                previous = Some(Cursor { position, byte });
                remaining = &block.text[byte + sentence.len()..end];
            }

            if previous.is_some() {
                return previous;
            }
        }
        if position.block > 0 {
            position.block -= 1;
        } else {
            position.spine = position.spine.checked_sub(1)?;
            position.block = book.spine[position.spine as usize]
                .blocks
                .len()
                .saturating_sub(1) as u32;
        }
    }
}

#[cfg(any(mobile, test))]
pub(super) fn chapter(book: &Book, cursor: Cursor) -> Option<&str> {
    let section = book.spine.get(cursor.position.spine as usize)?;

    Some(section.title.as_str()).filter(|title| !title.is_empty())
}

fn word_at(words: &[WordTiming], position: Duration) -> Option<Range<usize>> {
    let next = words.partition_point(|word| word.start <= position);
    let word = words.get(next.checked_sub(1)?)?;
    (position < word.end).then(|| word.text.clone())
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error(transparent)]
    Service(#[from] TtsServiceError),
    #[error("Couldn’t save the listening settings. Try again.")]
    Save,
    #[error("The sound stopped. Press play to try again.")]
    Playback,
    #[error("There is no more text to read.")]
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Mark {
    pub cursor: Cursor,
    pub word: Option<Range<usize>>,
}

const GLANCE: Duration = Duration::from_millis(25);
const LONGEST_NAP: Duration = Duration::from_millis(250);

enum Prepared {
    Begin(Sentence, Place),
    Audio(SpeechChunk, u16),
}

type Prefix = Box<dyn FnMut(&SpeechChunk) + Send>;

async fn prepare<F: Future<Output = Result<SpeechChunk, TtsServiceError>>>(
    sentences: impl Iterator<Item = Sentence>,
    settings: &TtsSettings,
    corrections: Arc<[Correction]>,
    ahead: Arc<Ahead>,
    queue: mpsc::UnboundedSender<Prepared>,
    synthesize: impl Fn(SpeechRequest, Prefix) -> F,
) -> Result<(), Error> {
    let advanced = &settings.advanced;
    let mut sentences = sentences.peekable();
    let mut early = true;

    while let Some(sentence) = sentences.next() {
        let characters = sentence.text.chars().count();
        let place = tokio::select! {
            _ = queue.closed() => break,
            place = ahead.take(characters) => place,
        };
        let unhurried = ahead.can_take_its_time(characters, settings.speed);
        let request = SpeechRequest {
            early,
            unhurried,
            ..sentence.request(settings, &corrections)
        };
        let pause = if sentences.peek().is_none() {
            0
        } else if sentence.paragraph_end {
            advanced.paragraph_pause_ms
        } else {
            advanced.sentence_pause_ms
        };

        early = false;

        if queue.send(Prepared::Begin(sentence, place)).is_err() {
            break;
        }

        let updates = queue.clone();
        let prefix: Prefix = Box::new(move |chunk| {
            let _ = updates.send(Prepared::Audio(chunk.clone(), 0));
        });
        let begun = Instant::now();
        let chunk = tokio::select! {
            _ = queue.closed() => break,
            chunk = synthesize(request, prefix) => chunk?,
        };

        ahead.made(&Made {
            speech: length(&chunk),
            pause: Duration::from_millis(pause.into()),
            work: begun.elapsed(),
            unhurried,
        });

        if queue.send(Prepared::Audio(chunk, pause)).is_err() {
            break;
        }
    }

    Ok(())
}

fn length(chunk: &SpeechChunk) -> Duration {
    Duration::from_secs_f64(chunk.samples.len() as f64 / f64::from(chunk.sample_rate.max(1)))
}

struct Playing {
    sentence: Sentence,
    start: Duration,
    words: Vec<WordTiming>,
    accepted: usize,
    slot: Option<Place>,
}

impl Playing {
    fn mark(&mut self, position: Duration) -> Mark {
        self.slot.take();

        let cursor = self.sentence.cursor;
        let word = word_at(&self.words, position.saturating_sub(self.start))
            .filter(|range| !range.is_empty() && self.sentence.text.get(range.clone()).is_some())
            .map(|range| cursor.byte + range.start..cursor.byte + range.end);

        Mark { cursor, word }
    }
}

fn until_something_changes(lines: &VecDeque<Playing>, position: Duration) -> Duration {
    let Some(line) = lines.front() else {
        return GLANCE;
    };
    let words = line
        .words
        .iter()
        .flat_map(|word| [line.start + word.start, line.start + word.end]);

    words
        .chain(lines.get(1).map(|next| next.start))
        .find(|change| *change > position)
        .map_or(GLANCE, |change| {
            (change - position).clamp(GLANCE, LONGEST_NAP)
        })
}

async fn play(
    ahead: Arc<Ahead>,
    mut ready: mpsc::UnboundedReceiver<Prepared>,
    mut pause: watch::Receiver<bool>,
    events: mpsc::UnboundedSender<Mark>,
) -> Result<(), Error> {
    let mut opening = pin!(SpeechStream::start(SPEECH_RATE));
    let mut opened = None::<SpeechStream>;
    let mut audio = None::<SpeechStream>;
    let mut lines = VecDeque::<Playing>::new();
    let mut paused = false;
    let mut finished = false;
    let mut last = None;
    let mut nap = GLANCE;

    loop {
        tokio::select! {
            _ = events.closed() => return Ok(()),
            changed = pause.changed() => {
                if changed.is_err() {
                    return Ok(());
                }
            },
            stream = &mut opening, if opened.is_none() && audio.is_none() => {
                opened = Some(stream?);
            }
            next = ready.recv(), if !finished => {
                match next {
                    Some(Prepared::Begin(sentence, slot)) => {
                        lines.push_back(Playing {
                            sentence,
                            start: audio.as_ref().map_or(Duration::ZERO, SpeechStream::duration),
                            words: Vec::new(),
                            accepted: 0,
                            slot: Some(slot),
                        });
                    }
                    Some(Prepared::Audio(chunk, pause_ms)) => {
                        if chunk.samples.is_empty() {
                            lines.pop_back();
                            continue;
                        }
                        if audio.is_none() {
                            if pause.wait_for(|paused| !paused).await.is_err() {
                                return Ok(());
                            }
                            audio = Some(match opened.take() {
                                Some(stream) if chunk.sample_rate == SPEECH_RATE => stream,
                                None if chunk.sample_rate == SPEECH_RATE => opening.as_mut().await?,
                                _ => SpeechStream::start(chunk.sample_rate).await?,
                            });
                            lines.front_mut().ok_or(Error::Playback)?.slot.take();
                        }

                        let stream = audio.as_mut().ok_or(Error::Playback)?;
                        let line = lines.back_mut().ok_or(Error::Playback)?;
                        let samples = chunk.samples.get(line.accepted..).ok_or(Error::Playback)?;

                        stream.append(samples, pause_ms);
                        line.accepted = chunk.samples.len();
                        line.words = chunk.words;
                    }
                    None => {
                        audio.as_ref().ok_or(Error::Empty)?.finish();
                        finished = true;
                    }
                }
            },
            _ = sleep(nap), if audio.is_some() && !paused => {}
        }

        nap = GLANCE;

        let Some(stream) = &audio else { continue };
        let requested = *pause.borrow_and_update();

        if requested != paused {
            let command = if requested {
                PlayerCommand::Pause
            } else {
                PlayerCommand::Play
            };

            stream
                .session()
                .send(command)
                .await
                .map_err(TtsServiceError::from)?;
            paused = requested;
        }

        if paused {
            continue;
        }

        let snapshot = stream.session().snapshot();

        if stream.drained() {
            return if finished {
                Ok(())
            } else {
                Err(Error::Playback)
            };
        }

        match snapshot.phase {
            PlaybackPhase::Ready => {}
            PlaybackPhase::Loading | PlaybackPhase::Idle | PlaybackPhase::Ended => continue,
            _ => return Err(Error::Playback),
        }

        while lines
            .get(1)
            .is_some_and(|next| next.start <= snapshot.position)
        {
            lines.pop_front();
        }

        ahead.heard(snapshot.position);
        nap = until_something_changes(&lines, snapshot.position);

        let line = lines.front_mut().ok_or(Error::Playback)?;
        let mark = line.mark(snapshot.position);

        if last.as_ref() != Some(&mark) {
            if events.send(mark.clone()).is_err() {
                return Ok(());
            }

            last = Some(mark);
        }
    }
}

pub(super) enum Source {
    Book(Arc<Book>, Cursor),
    Sample(&'static str),
}

fn supply(settings: &TtsSettings) -> Supply {
    if settings.model == Some(ModelId::Device) || settings.host.is_some() {
        Supply::Batches
    } else {
        Supply::Steady {
            sentences: usize::from(settings.advanced.lookahead_sentences.clamp(1, 8)),
        }
    }
}

pub(super) async fn narrate(
    app: Arc<App>,
    settings: TtsSettings,
    stand_ins: Arc<[String]>,
    corrections: Arc<[Correction]>,
    source: Source,
    pause: watch::Receiver<bool>,
    events: mpsc::UnboundedSender<Mark>,
) -> Result<(), Error> {
    let sentences: Box<dyn Iterator<Item = Sentence> + Send> = match source {
        Source::Book(book, cursor) => Box::new(Sentences { book, cursor }),
        Source::Sample(line) => Box::new(iter::once(Sentence {
            cursor: Cursor::default(),
            text: line.into(),
            paragraph_end: false,
        })),
    };
    let ahead = Ahead::new(supply(&settings));
    let (queue, ready) = mpsc::unbounded_channel();

    let producer = prepare(
        sentences,
        &settings,
        corrections,
        ahead.clone(),
        queue,
        |request, prefix| {
            let request = SpeechRequest {
                stand_ins: stand_ins.clone(),
                ..request
            };

            app.speak_with_progress(request, prefix)
        },
    );

    tokio::try_join!(producer, play(ahead, ready, pause, events))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, collections::VecDeque, sync::Arc, time::Duration};

    use akaru_app::{Book, BookPosition, TtsSettings};
    use akaru_tts::{SpeechChunk, WordTiming};
    use parking_lot::Mutex;
    use tokio::sync::mpsc;

    use super::{
        Cursor, GLANCE, LONGEST_NAP, Playing, Prepared, Sentences, adjacent, chapter, prepare,
        sentence_at, supply, until_something_changes, word_at,
    };
    use crate::pages::read_aloud::supply::Ahead;

    #[test]
    fn the_chapter_that_is_read_is_named_by_its_own_section() {
        let mut book = Book::from_html("Test".into(), "<p>One.</p>").unwrap();

        book.spine.push(book.spine[0].clone());
        book.spine.push(book.spine[0].clone());
        book.spine[0].title = "The quay".into();
        book.spine[1].title = "The lamp".into();
        book.spine[2].title = String::new();

        let named = |spine| {
            chapter(
                &book,
                Cursor {
                    position: BookPosition { spine, block: 0 },
                    byte: 0,
                },
            )
        };

        assert_eq!(named(0), Some("The quay"));
        assert_eq!(named(1), Some("The lamp"));
        assert_eq!(named(2), None);
        assert_eq!(named(3), None);
    }

    #[test]
    fn unicode_sentences_keep_byte_anchors_and_cross_sections_in_both_directions() {
        let mut book =
            Book::from_html("Test".into(), "<p>“Über 3.5?” Yes!</p><p>雨。風！</p>").unwrap();

        book.spine.push(book.spine[0].clone());

        let source = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        };
        let book = source.book.clone();
        let lines: Vec<_> = source.take(5).collect();

        assert_eq!(
            lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            ["“Über 3.5?”", "Yes!", "雨。", "風！", "“Über 3.5?”"]
        );
        assert_eq!(lines[1].cursor.byte, "“Über 3.5?” ".len());
        assert!(!lines[0].paragraph_end);
        assert!(lines[1].paragraph_end);
        assert_eq!(lines[4].cursor.position.spine, 1);

        for pair in lines.windows(2) {
            assert_eq!(
                adjacent(book.clone(), pair[0].cursor, 1),
                Some(pair[1].cursor)
            );
            assert_eq!(
                adjacent(book.clone(), pair[1].cursor, -1),
                Some(pair[0].cursor)
            );
        }
    }

    #[test]
    fn clicks_use_narration_boundaries_in_the_requested_section_and_block() {
        let mut book = Book::from_html(
            "Test".into(),
            "<p>Other.</p><p>Dr. Green? 雨。風！</p><img alt='Cover' src='cover.jpg'>",
        )
        .unwrap();

        book.spine.push(book.spine[0].clone());

        let position = BookPosition { spine: 1, block: 1 };
        let text = &book.spine[1].blocks[1].text;

        let clicked = |offset| sentence_at(&book, position, offset).map(|range| &text[range]);
        let rain = "Dr. Green? ".len();

        assert_eq!(clicked(0), Some("Dr. Green?"));
        assert_eq!(clicked(5), Some("Dr. Green?"));
        assert_eq!(clicked(rain - 1), Some("Dr. Green?"));
        assert_eq!(clicked(rain), Some("雨。"));
        assert_eq!(clicked(rain + 1), None);
        assert_eq!(clicked(rain + "雨。".len()), Some("風！"));
        assert_eq!(clicked(text.len()), Some("風！"));
        assert_eq!(clicked(text.len() + 1), None);
        assert_eq!(
            sentence_at(
                &book,
                BookPosition {
                    block: 2,
                    ..position
                },
                0
            ),
            None
        );
        assert_eq!(
            sentence_at(
                &book,
                BookPosition {
                    spine: 2,
                    ..position
                },
                0
            ),
            None
        );
    }

    #[tokio::test]
    async fn lookahead_reserves_capacity_before_generating_audio() {
        let long = "word ".repeat(30);
        let text = format!("<p>One {long}. Two {long}. Three {long}. Four {long}.</p>");
        let book = Book::from_html("Test".into(), &text).unwrap();
        let source = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        };
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let count = Cell::new(0);
        let settings = TtsSettings::default();

        let mut producer = std::pin::pin!(prepare(
            source,
            &settings,
            Arc::default(),
            Ahead::new(supply(&settings)),
            sender,
            |_, _| {
                count.set(count.get() + 1);
                async { Ok(SpeechChunk::default()) }
            }
        ));

        assert!(futures_util::poll!(&mut producer).is_pending());
        assert_eq!(count.get(), 2);

        let Prepared::Begin(line, permit) = receiver.recv().await.unwrap() else {
            panic!()
        };

        assert!(line.text.starts_with("One"));
        assert!(futures_util::poll!(&mut producer).is_pending());
        assert_eq!(count.get(), 2);

        drop(permit);

        assert!(futures_util::poll!(&mut producer).is_pending());
        assert_eq!(count.get(), 3);

        drop(receiver);
        producer.await.unwrap();

        assert_eq!(count.get(), 3);
    }

    #[tokio::test]
    async fn short_lines_are_prepared_further_ahead_than_the_sentence_setting() {
        let book = Book::from_html("Test".into(), "<p>One. Two. Three. Four. Five.</p>").unwrap();
        let source = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        };
        let (sender, _receiver) = mpsc::unbounded_channel();
        let early = Mutex::new(Vec::new());
        let mut settings = TtsSettings::default();

        settings.advanced.lookahead_sentences = 1;

        prepare(
            source,
            &settings,
            Arc::default(),
            Ahead::new(supply(&settings)),
            sender,
            |request, _| {
                early.lock().push(request.early);
                async { Ok(SpeechChunk::default()) }
            },
        )
        .await
        .unwrap();

        assert_eq!(*early.lock(), [true, false, false, false, false]);
    }

    #[tokio::test]
    async fn a_prefix_is_available_before_completion_and_stopping_cancels_the_pending_sentence() {
        let book = Book::from_html("Test".into(), "<p>“Stop!” Run.</p>").unwrap();
        let source = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        };
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let settings = TtsSettings::default();

        let mut producer = std::pin::pin!(prepare(
            source,
            &settings,
            Arc::default(),
            Ahead::new(supply(&settings)),
            sender,
            |_, mut prefix| async move {
                prefix(&SpeechChunk {
                    samples: vec![0.5],
                    sample_rate: 24000,
                    words: vec![],
                });
                std::future::pending().await
            }
        ));

        assert!(futures_util::poll!(&mut producer).is_pending());
        assert!(matches!(receiver.recv().await, Some(Prepared::Begin(..))));
        assert!(
            matches!(receiver.recv().await, Some(Prepared::Audio(chunk, 0)) if chunk.samples == [0.5])
        );
        assert!(futures_util::poll!(&mut producer).is_pending());

        drop(receiver);

        assert!(futures_util::poll!(&mut producer).is_ready());
    }

    #[tokio::test]
    async fn pauses_follow_completed_sentences_and_skip_the_last_line() {
        let book = Book::from_html("Test".into(), "<p>One. Two.</p><p>Three.</p>").unwrap();
        let source = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        };
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let mut settings = TtsSettings::default();

        settings.advanced.lookahead_sentences = 3;

        prepare(
            source,
            &settings,
            Arc::default(),
            Ahead::new(supply(&settings)),
            sender,
            |_, _| async { Ok(SpeechChunk::default()) },
        )
        .await
        .unwrap();

        for pause in [120, 350, 0] {
            assert!(matches!(receiver.recv().await, Some(Prepared::Begin(..))));
            assert!(matches!(receiver.recv().await, Some(Prepared::Audio(_, ms)) if ms == pause));
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn speech_wav_has_pcm_samples_and_is_removed_when_stopped() {
        const CHILD: &str = "AKARU_TTS_TEST_CACHE";

        if std::env::var_os(CHILD).is_none() {
            let cache = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("speech_wav_has_pcm_samples_and_is_removed_when_stopped")
                .env(CHILD, "1")
                .env("XDG_CACHE_HOME", cache.path())
                .status()
                .unwrap();

            assert!(status.success());

            return;
        }

        let app = akaru_app::App::synthetic().unwrap();
        let chunk = SpeechChunk {
            samples: vec![-0.5, 0.0, 0.5],
            sample_rate: 24000,
            words: vec![],
        };

        let wav = app.write_speech_wav(&chunk).unwrap();
        let path = wav.path().to_owned();
        let bytes = std::fs::read(&path).unwrap();

        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[24..28], &24000_u32.to_le_bytes());
        assert_eq!(&bytes[44..], &[0, 192, 0, 0, 0, 64]);

        drop(wav);

        assert!(!path.exists());

        app.shutdown().await;
    }

    #[test]
    fn continuous_clock_maps_each_line_to_its_own_word_offsets() {
        let book = Book::from_html("Test".into(), "<p>Other. Café here.</p>").unwrap();
        let sentence = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        }
        .nth(1)
        .unwrap();
        let start = Duration::from_secs(3);

        let mut line = Playing {
            sentence,
            start,
            words: vec![WordTiming {
                text: 0.."Café".len(),
                start: Duration::ZERO,
                end: Duration::from_millis(200),
            }],
            accepted: 4800,
            slot: None,
        };

        let mark = line.mark(start + Duration::from_millis(100));

        assert_eq!(mark.cursor.byte, "Other. ".len());
        assert_eq!(mark.word, Some("Other. ".len().."Other. Café".len()));
        assert_eq!(line.mark(start + Duration::from_millis(200)).word, None);
    }

    #[test]
    fn the_highlight_rests_until_the_next_word_begins_or_ends() {
        let ms = Duration::from_millis;
        let book = Book::from_html("Test".into(), "<p>One two. Three.</p>").unwrap();
        let mut sentences = Sentences {
            book: book.into(),
            cursor: Cursor::default(),
        };

        let mut line = |start, words| Playing {
            sentence: sentences.next().unwrap(),
            start,
            words,
            accepted: 0,
            slot: None,
        };
        let word = |text, start, end| WordTiming {
            text,
            start: ms(start),
            end: ms(end),
        };

        let lines = VecDeque::from([
            line(ms(1000), vec![word(0..3, 0, 200), word(4..7, 210, 900)]),
            line(ms(2000), Vec::new()),
        ]);
        let nap = |at| until_something_changes(&lines, ms(at));

        assert_eq!(nap(1050), ms(150));
        assert_eq!(nap(1199), GLANCE);
        assert_eq!(nap(1300), LONGEST_NAP);
        assert_eq!(nap(1950), ms(50));
        assert_eq!(nap(2100), GLANCE);
        assert_eq!(until_something_changes(&VecDeque::new(), ms(5)), GLANCE);
    }

    #[test]
    fn playback_uses_half_open_intervals_and_clears_silent_gaps() {
        let ms = Duration::from_millis;
        let words = [
            WordTiming {
                text: 0..4,
                start: ms(10),
                end: ms(90),
            },
            WordTiming {
                text: 5..10,
                start: ms(110),
                end: ms(200),
            },
        ];

        assert_eq!(word_at(&words, ms(9)), None);
        assert_eq!(word_at(&words, ms(10)), Some(0..4));
        assert_eq!(word_at(&words, ms(90)), None);
        assert_eq!(word_at(&words, ms(155)), Some(5..10));
        assert_eq!(word_at(&words, ms(200)), None);
    }
}
