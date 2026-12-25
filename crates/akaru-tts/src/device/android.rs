use std::{
    thread,
    time::{Duration, Instant},
};

use super::{DeviceError, DeviceVoice, Grade};

const ASK_AGAIN: Duration = Duration::from_millis(200);

const SIXTEEN_BITS: i32 = 2;
const EIGHT_BITS: i32 = 3;
const FLOATS: i32 = 4;

const FAIR: i32 = 300;
const HIGH: i32 = 400;
const VERY_HIGH: i32 = 500;

pub fn voices_once_loaded(
    patience: Duration,
    ask: impl Fn() -> Result<Vec<DeviceVoice>, DeviceError>,
) -> Result<Vec<DeviceVoice>, DeviceError> {
    let begun = Instant::now();

    loop {
        let voices = ask()?;

        if voices.iter().any(DeviceVoice::is_usable) || begun.elapsed() >= patience {
            return Ok(voices);
        }
        thread::sleep(ASK_AGAIN);
    }
}

pub fn sound_from_android(
    format: i32,
    channels: usize,
    bytes: &[u8],
) -> Result<Vec<f32>, DeviceError> {
    let channels = channels.max(1);

    match format {
        SIXTEEN_BITS => Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .step_by(channels)
            .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0)
            .collect()),
        EIGHT_BITS => Ok(bytes
            .iter()
            .step_by(channels)
            .map(|sample| (f32::from(*sample) - 128.0) / 128.0)
            .collect()),
        FLOATS => Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .step_by(channels)
            .map(|sample| f32::from_le_bytes(*sample))
            .collect()),
        _ => Err(DeviceError::Format { format }),
    }
}

pub fn voice_from_android(row: &str) -> Option<DeviceVoice> {
    let mut cells = row.split('\t');

    let mut next = || cells.next();

    let id = next()?;
    let tag = next()?;
    let language = next()?;
    let region = next()?;
    let quality = next()?.parse::<i32>().ok()?;
    let sends_text_away = next()? == "true";
    let features = next()?.split(' ').collect::<Vec<_>>();

    Some(DeviceVoice {
        id: id.to_owned(),
        name: None,
        tag: tag.to_owned(),
        language: language.to_owned(),
        region: region.to_owned(),
        gender: gender(id),
        grade: match quality {
            VERY_HIGH.. => Grade::Best,
            HIGH.. => Grade::Good,
            FAIR.. => Grade::Plain,
            _ => Grade::Robot,
        },
        usual: features.contains(&"legacySetLanguageVoice"),
        joke: false,
        installed: !features.contains(&"notInstalled"),
        sends_text_away,
    })
}

fn gender(id: &str) -> &'static str {
    if id.contains("#female") {
        "Female"
    } else if id.contains("#male") {
        "Male"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::{sound_from_android, voice_from_android};
    use crate::{DeviceError, Grade};

    #[test]
    fn the_sound_of_every_android_format_becomes_the_same_samples() {
        let half = 16_384_i16.to_le_bytes();
        let other = (-1_i16).to_le_bytes();

        let stereo = [half, other, half, other].concat();
        let floats = [0.5_f32.to_le_bytes(), (-0.25_f32).to_le_bytes()].concat();

        assert_eq!(sound_from_android(2, 1, &half).unwrap(), [0.5]);
        assert_eq!(sound_from_android(2, 2, &stereo).unwrap(), [0.5, 0.5]);
        assert_eq!(sound_from_android(3, 1, &[128, 192]).unwrap(), [0.0, 0.5]);
        assert_eq!(sound_from_android(4, 1, &floats).unwrap(), [0.5, -0.25]);
        assert_eq!(
            sound_from_android(22, 1, &[]),
            Err(DeviceError::Format { format: 22 })
        );
    }

    #[test]
    fn a_voice_that_needs_the_network_or_a_download_is_known_as_such() {
        let local = voice_from_android(
            "en-us-x-sfg#female_1-local\ten-US\tEnglish\tUnited States\t400\tfalse\tnetworkTimeoutMs",
        )
        .unwrap();
        let network = voice_from_android(
            "en-us-x-sfg-network\ten-US\tEnglish\tUnited States\t400\ttrue\tnetworkTimeoutMs notInstalled",
        )
        .unwrap();
        let usual = voice_from_android(
            "en-US-language\ten-US\tEnglish\tUnited States\t300\tfalse\tlegacySetLanguageVoice",
        )
        .unwrap();

        assert_eq!(local.gender, "Female");
        assert_eq!(local.grade, Grade::Good);
        assert!(local.installed && !local.sends_text_away && !local.usual);
        assert!(network.sends_text_away && !network.installed);
        assert!(usual.usual && usual.grade == Grade::Plain);
        assert_eq!(voice_from_android("broken row"), None);
    }
}
