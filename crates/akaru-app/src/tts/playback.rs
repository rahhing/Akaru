mod stream;
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use akaru_player::{MediaSource, PlayerSession, SessionConfig, StartupProfile};
use akaru_tts::SpeechChunk;
pub use stream::SpeechStream;
use uuid::Uuid;

use crate::{App, TtsServiceError as Error, cache_directory};

pub struct SpeechWav(PathBuf);

impl SpeechWav {
    pub fn path(&self) -> &Path {
        &self.0
    }

    fn write(directory: &Path, chunk: &SpeechChunk) -> Result<Self, Error> {
        let rate = chunk.sample_rate;
        let byte_rate = rate
            .checked_mul(2)
            .filter(|rate| *rate > 0)
            .ok_or(Error::SampleRate(rate))?;
        let size = u32::try_from(chunk.samples.len())
            .ok()
            .and_then(|length| length.checked_mul(2))
            .filter(|length| *length <= u32::MAX - 36)
            .ok_or(Error::WaveLength)?;
        let path = directory.join(format!("{}.wav", Uuid::new_v4()));
        let mut options = File::options();

        fs::create_dir_all(directory)?;
        options.create_new(true).write(true);

        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;

            options.mode(0o600);
        }

        let file = options.open(&path)?;
        let wav = Self(path);
        let mut out = BufWriter::new(file);

        out.write_all(b"RIFF")?;
        out.write_all(&(36 + size).to_le_bytes())?;
        out.write_all(b"WAVEfmt ")?;
        out.write_all(&16_u32.to_le_bytes())?;
        out.write_all(&1_u16.to_le_bytes())?;
        out.write_all(&1_u16.to_le_bytes())?;
        out.write_all(&rate.to_le_bytes())?;
        out.write_all(&byte_rate.to_le_bytes())?;
        out.write_all(&2_u16.to_le_bytes())?;
        out.write_all(&16_u16.to_le_bytes())?;
        out.write_all(b"data")?;
        out.write_all(&size.to_le_bytes())?;

        for sample in &chunk.samples {
            let pcm = (sample * 32768.0).round() as i16;

            out.write_all(&pcm.to_le_bytes())?;
        }

        out.flush()?;

        Ok(wav)
    }
}

impl Drop for SpeechWav {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub struct SpeechPlayback {
    session: PlayerSession,
    _wav: SpeechWav,
}

impl SpeechPlayback {
    pub fn position(&self) -> Duration {
        self.session.snapshot().position
    }

    pub fn session(&self) -> &PlayerSession {
        &self.session
    }

    async fn start(wav: SpeechWav, profile: StartupProfile) -> Result<Self, Error> {
        let media = MediaSource::new(wav.path().to_str().ok_or(Error::WavePath)?);
        let (session, loaded) = tokio::task::spawn_blocking(move || {
            PlayerSession::open(media, SessionConfig::new(profile))
        })
        .await??;

        loaded.await?;

        Ok(Self { session, _wav: wav })
    }
}

fn audio_profile() -> StartupProfile {
    let profile = StartupProfile::audio_only()
        .with_option("keep-open", "no")
        .with_option("user-agent", akaru_net::akaru_user_agent());

    #[cfg(feature = "stand-in")]
    let profile = if crate::stand_in::is_silent() {
        StartupProfile {
            audio_output: akaru_player::profile::AudioOutput::Null,
            ..profile
        }
    } else {
        profile
    };

    profile
}

impl App {
    pub fn write_speech_wav(&self, chunk: &SpeechChunk) -> Result<SpeechWav, Error> {
        SpeechWav::write(&cache_directory()?.join("tts"), chunk)
    }

    pub async fn play_speech_wav(&self, wav: SpeechWav) -> Result<SpeechPlayback, Error> {
        SpeechPlayback::start(wav, audio_profile()).await
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use akaru_player::{
        PlaybackPhase,
        profile::{AudioOutput, VideoOutput},
    };
    use akaru_tts::SpeechChunk;
    use tempfile::tempdir;
    use tokio::time::{sleep, timeout};

    use super::{Error, SpeechPlayback, SpeechWav, audio_profile};

    #[test]
    fn writes_mono_pcm_with_saturation_and_removes_it_on_drop() {
        let root = tempdir().unwrap();
        let chunk = SpeechChunk {
            samples: vec![-1.2, -0.5, 0.0, 0.5, 1.2],
            sample_rate: 24000,
            words: vec![],
        };

        let wav = SpeechWav::write(root.path(), &chunk).unwrap();
        let path = wav.path().to_owned();
        let bytes = fs::read(&path).unwrap();

        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[4..8], &46_u32.to_le_bytes());
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(&bytes[16..24], &[16, 0, 0, 0, 1, 0, 1, 0]);
        assert_eq!(&bytes[24..28], &24000_u32.to_le_bytes());
        assert_eq!(&bytes[28..32], &48000_u32.to_le_bytes());
        assert_eq!(&bytes[32..36], &[2, 0, 16, 0]);
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(&bytes[40..44], &10_u32.to_le_bytes());
        assert_eq!(&bytes[44..], &[0, 128, 0, 192, 0, 0, 0, 64, 255, 127]);

        drop(wav);

        assert!(!path.exists());
        assert!(matches!(
            SpeechWav::write(root.path(), &SpeechChunk::default()),
            Err(Error::SampleRate(0))
        ));
    }

    #[tokio::test]
    async fn audio_only_player_reports_position_and_owns_the_file_until_stopped() {
        let root = tempdir().unwrap();
        let chunk = SpeechChunk {
            samples: vec![0.0; 24000],
            sample_rate: 24000,
            words: vec![],
        };

        let wav = SpeechWav::write(root.path(), &chunk).unwrap();
        let path = wav.path().to_owned();
        let mut profile = audio_profile();

        assert_eq!(profile.video_output, VideoOutput::Disabled);

        profile.audio_output = AudioOutput::Null;

        let playback = SpeechPlayback::start(wav, profile).await.unwrap();

        timeout(Duration::from_secs(5), async {
            while playback.position().is_zero() {
                assert_ne!(playback.session().snapshot().phase, PlaybackPhase::Failed);

                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();

        assert!(path.exists());
        assert!(playback.session().snapshot().video.is_none());

        drop(playback);

        assert!(!path.exists());
    }
}

#[cfg(test)]
mod bench;
