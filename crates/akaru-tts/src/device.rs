mod android;
mod cast;
mod hearing;
mod marks;
mod resample;
mod speaker;
#[cfg(test)]
mod tests;
mod tried;

use std::sync::atomic::AtomicBool;

pub use self::{
    android::{sound_from_android, voice_from_android, voices_once_loaded},
    cast::{Cast, choose, stand_ins},
    hearing::Hearing,
    marks::{DeviceMark, marks_from_android},
    speaker::Speaker,
    tried::TriedVoices,
};
use crate::{ModelFamily, ModelId, ModelSpec, Requirements};

pub(crate) static SPEC: ModelSpec = ModelSpec {
    id: ModelId::Device,
    family: ModelFamily::Device,
    name: "Voices of this device",
    summary: "Ready at once, with nothing to download, and easy on the battery.",
    parameters: 0,
    license: "",
    repository: "",
    revision: "",
    files: &[],
    voices: &[],
    requirements: Requirements {
        memory_minimum: 0,
        memory_recommended: 0,
        threads_minimum: 0,
        threads_recommended: 0,
        gpu_memory_recommended: None,
        disk: 0,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum DeviceError {
    #[error("this device has no speech engine")]
    NoEngine,
    #[error("the speech engine of this device does not answer")]
    NoAnswer,
    #[error("the speech engine of this device gave up with code {code}")]
    Refused { code: i32 },
    #[error("the speech engine of this device sends sound in the unknown format {format}")]
    Format { format: i32 },
    #[error("the speech engine of this device sends {rate} samples a second")]
    Rate { rate: u32 },
    #[error("speech can't be {speed} times as fast")]
    Speed { speed: f32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Robot,
    #[default]
    Plain,
    Good,
    Best,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceVoice {
    pub id: String,
    pub name: Option<String>,
    pub tag: String,
    pub language: String,
    pub region: String,
    pub gender: &'static str,
    pub grade: Grade,
    pub usual: bool,
    pub joke: bool,
    pub installed: bool,
    pub sends_text_away: bool,
}

impl DeviceVoice {
    fn is_usable(&self) -> bool {
        self.installed && !self.joke && !self.sends_text_away
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceSpeech {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub marks: Vec<DeviceMark>,
}

pub trait DeviceVoices: Send + Sync {
    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError>;

    fn languages(&self) -> Vec<String>;

    fn speak(
        &self,
        text: &str,
        voice: &str,
        cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError>;

    fn more_voices(&self) -> &'static str {
        ""
    }

    fn rest(&self) {}
}
