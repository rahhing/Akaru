use std::{
    collections::VecDeque,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_player::{
    MediaSource, PlayerEvent, PlayerSession, ProtocolStream, SessionConfig, StartupProfile,
};
use parking_lot::{Condvar, Mutex};

use super::{Error, audio_profile};

#[derive(Default)]
struct Buffer {
    bytes: VecDeque<u8>,
    finished: bool,
}

#[derive(Clone, Default)]
struct Pcm(Arc<(Mutex<Buffer>, Condvar)>);

impl Pcm {
    fn finish(&self) {
        self.0.0.lock().finished = true;
        self.0.1.notify_all();
    }

    fn append(&self, samples: &[f32], silence: usize) {
        let (buffer, ready) = &*self.0;
        let mut buffer = buffer.lock();

        buffer.bytes.extend(
            samples
                .iter()
                .flat_map(|x| ((x * 32768.).round() as i16).to_le_bytes()),
        );
        buffer.bytes.extend(std::iter::repeat_n(0, silence * 2));
        ready.notify_one();
    }
}

impl Read for Pcm {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let (buffer, ready) = &*self.0;
        let mut buffer = buffer.lock();

        while !buffer.finished && buffer.bytes.is_empty() && !out.is_empty() {
            ready.wait(&mut buffer);
        }
        buffer.bytes.read(out)
    }
}

impl Seek for Pcm {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub struct SpeechStream {
    session: PlayerSession,
    pcm: Pcm,
    rate: u32,
    samples: u64,
    drained: Arc<AtomicBool>,
}

impl SpeechStream {
    pub async fn start(rate: u32) -> Result<Self, Error> {
        Self::open(rate, audio_profile()).await
    }

    pub(super) async fn open(rate: u32, profile: StartupProfile) -> Result<Self, Error> {
        if !(1000..=384000).contains(&rate) {
            return Err(Error::SampleRate(rate));
        }

        let profile = profile
            .with_option("demuxer", "+rawaudio")
            .with_option("demuxer-rawaudio-channels", "mono")
            .with_option("demuxer-rawaudio-rate", rate.to_string())
            .with_option("demuxer-rawaudio-format", "s16le")
            .with_option("stream-buffer-size", "4096")
            .with_option("cache", "no")
            .with_option("audio-buffer", "0.1")
            .with_option("gapless-audio", "no");
        let drained = Arc::new(AtomicBool::new(false));
        let done = drained.clone();

        let config =
            SessionConfig::new(profile).with_listener(Arc::new(move |event: &PlayerEvent| {
                if matches!(event, PlayerEvent::EndOfFile { error: None, .. }) {
                    done.store(true, Ordering::Release);
                }
            }));
        let session = tokio::task::spawn_blocking(move || PlayerSession::start(config)).await??;
        let pcm = Pcm::default();
        let reader = pcm.clone();

        session.register_stream_protocol("speech", move |_| {
            let stop = reader.clone();

            Ok(ProtocolStream::new(reader.clone(), -1).with_cancel(move || stop.finish()))
        })?;

        let stream = Self {
            session,
            pcm,
            rate,
            samples: 0,
            drained,
        };

        stream
            .session
            .load(MediaSource::new("speech://narration"))
            .await?;

        Ok(stream)
    }

    pub fn drained(&self) -> bool {
        self.drained.load(Ordering::Acquire)
    }

    pub fn session(&self) -> &PlayerSession {
        &self.session
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples as f64 / f64::from(self.rate))
    }

    pub fn append(&mut self, samples: &[f32], pause_ms: u16) {
        let silence = (u64::from(self.rate) * u64::from(pause_ms) / 1000) as usize;

        self.pcm.append(samples, silence);
        self.samples += (samples.len() + silence) as u64;
    }

    pub fn finish(&self) {
        self.pcm.finish();
    }
}

impl Drop for SpeechStream {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Read, time::Duration};

    use akaru_player::{PlaybackPhase, profile::AudioOutput};
    use tokio::time::{sleep, timeout};

    use super::{Pcm, SpeechStream, audio_profile};

    #[test]
    fn concatenates_pcm_and_only_the_requested_silence() {
        let mut pcm = Pcm::default();
        let mut data = Vec::new();

        pcm.append(&[0.5], 0);
        pcm.append(&[-0.5], 2);
        pcm.append(&[1.0], 0);
        pcm.finish();
        pcm.read_to_end(&mut data).unwrap();

        assert_eq!(data, [0, 64, 0, 192, 0, 0, 0, 0, 255, 127]);
    }

    #[tokio::test]
    async fn one_clock_plays_before_eof_and_drains_the_next_chunk() {
        timeout(Duration::from_secs(5), async {
            let mut profile = audio_profile();

            profile.audio_output = AudioOutput::Null;

            let mut stream = SpeechStream::open(24000, profile).await.unwrap();
            let mut furthest = Duration::ZERO;

            stream.append(&[0.; 14400], 100);
            while stream.session().snapshot().position.is_zero() {
                assert_ne!(stream.session().snapshot().phase, PlaybackPhase::Failed);

                sleep(Duration::from_millis(10)).await;
            }
            stream.append(&[0.; 9600], 0);
            stream.finish();

            assert_eq!(stream.duration(), Duration::from_millis(1100));

            while !stream.drained() {
                furthest = furthest.max(stream.session().snapshot().position);
                sleep(Duration::from_millis(10)).await;
            }

            assert!(furthest > Duration::from_millis(700), "{furthest:?}");
        })
        .await
        .unwrap();
    }
}
