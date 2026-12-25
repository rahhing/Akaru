use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::Refusal;

pub const MAX_LINE: usize = 8 * 1024;
const SPEEDS: std::ops::RangeInclusive<f32> = 0.5..=2.0;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OfferedVoice {
    pub id: String,
    pub name: String,
    pub language: String,
    pub accent: String,
    pub gender: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OfferedModel {
    pub id: String,
    pub voices: Vec<OfferedVoice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct VoiceOffer {
    pub computer: String,
    pub models: Vec<OfferedModel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Pronunciation {
    pub written: String,
    pub spoken: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SpeechOrder {
    pub model: String,
    pub voice: String,
    pub speed: f32,
    pub text: String,
    pub pronunciations: Vec<Pronunciation>,
    pub early: bool,
    pub unhurried: bool,
}

impl SpeechOrder {
    pub(crate) fn validate(&self) -> Result<(), Refusal> {
        if self.text.len() > MAX_LINE || !SPEEDS.contains(&self.speed) {
            return Err(Refusal::Line);
        }

        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SpokenWord {
    pub start: u32,
    pub end: u32,
    pub from_ms: u32,
    pub to_ms: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpokenPart {
    pub rate: u32,
    pub sound: Vec<i16>,
    pub words: Vec<SpokenWord>,
}

pub type Speaking = Pin<Box<dyn Future<Output = Result<(), Refusal>> + Send>>;

pub trait SharedVoices: Send + Sync {
    fn offer(&self) -> Result<Vec<OfferedModel>, Refusal>;
    fn speak(&self, order: SpeechOrder, parts: UnboundedSender<SpokenPart>) -> Speaking;
}
