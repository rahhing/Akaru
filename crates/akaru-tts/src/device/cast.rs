use std::{cmp::Reverse, collections::HashMap};

use super::DeviceVoice;
use crate::Voice;

const USUAL: &str = "Usual voice";
const REGIONS: [(&str, &str); 2] = [("en", "US"), ("zh", "CN")];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cast {
    pub voices: Vec<Voice>,
    pub familiar: usize,
}

impl Cast {
    pub fn of(voices: Vec<DeviceVoice>, languages: &[String]) -> Self {
        let mut voices = voices
            .into_iter()
            .filter(DeviceVoice::is_usable)
            .collect::<Vec<_>>();
        let place = |voice: &DeviceVoice| {
            languages
                .iter()
                .position(|language| speaks(&voice.tag, language))
                .unwrap_or(languages.len())
        };

        voices.sort_by_cached_key(|voice| {
            (
                place(voice),
                if place(voice) < languages.len() {
                    String::new()
                } else {
                    voice.language.clone()
                },
                Reverse(voice.grade),
                Reverse(voice.usual),
                away_from_home(&voice.tag, languages),
                voice.region.clone(),
                voice.name.clone(),
                voice.id.clone(),
            )
        });

        let familiar = voices
            .iter()
            .filter(|voice| place(voice) < languages.len())
            .count();

        Self {
            voices: named(voices),
            familiar,
        }
    }
}

pub fn choose(voices: &[Voice], wanted: &str, language: Option<&str>) -> Option<usize> {
    let understands = |voice: &Voice| language.is_none_or(|language| speaks(&voice.tag, language));
    let kept = voices.iter().position(|voice| voice.id == wanted);

    match kept {
        Some(index) if understands(&voices[index]) || !voices.iter().any(understands) => {
            Some(index)
        }
        _ => voices
            .iter()
            .position(understands)
            .or_else(|| (!voices.is_empty()).then_some(0)),
    }
}

pub(super) fn speaks(tag: &str, language: &str) -> bool {
    main_part(tag).eq_ignore_ascii_case(main_part(language))
}

fn main_part(tag: &str) -> &str {
    tag.split(['-', '_']).next().unwrap_or(tag)
}

fn region(tag: &str) -> Option<&str> {
    tag.split(['-', '_'])
        .skip(1)
        .find(|part| part.len() == 2 || part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()))
}

fn away_from_home(tag: &str, languages: &[String]) -> bool {
    let home = languages
        .iter()
        .filter(|language| speaks(tag, language))
        .find_map(|language| region(language))
        .or_else(|| {
            REGIONS
                .iter()
                .find(|(language, _)| speaks(tag, language))
                .map(|(_, region)| *region)
        });

    home.is_some_and(|home| region(tag).is_none_or(|region| !region.eq_ignore_ascii_case(home)))
}

fn named(voices: Vec<DeviceVoice>) -> Vec<Voice> {
    let mut counts = HashMap::<String, usize>::new();

    voices
        .into_iter()
        .map(|voice| {
            let name = voice.name.unwrap_or_else(|| {
                if voice.usual {
                    return USUAL.to_owned();
                }

                let count = counts.entry(voice.tag.to_lowercase()).or_default();

                *count += 1;
                format!("Voice {count}")
            });

            Voice {
                id: voice.id,
                name,
                language: voice.language,
                accent: voice.region,
                gender: voice.gender.to_owned(),
                tag: voice.tag,
            }
        })
        .collect()
}
