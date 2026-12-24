use akaru_types::stable_enum;
use serde::{Deserialize, Serialize};

pub const LOUDEST_VOLUME: u8 = 150;

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum PlayerStyle {
        #[default]
        Match = "match",
        Islands = "islands",
        Floating = "floating",
        BigType = "big-type",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum SubtitleMode {
        #[default]
        Always = "always",
        ForeignAudio = "foreign-audio",
        SignsOnly = "signs-only",
        Off = "off",
    }
}

impl SubtitleMode {
    pub(super) const fn from_switch(enabled: bool) -> Self {
        if enabled { Self::Always } else { Self::Off }
    }
}

pub const DEFAULT_TRACK_LANGUAGE: &str = "en";

pub(super) fn language_or_default(stored: String) -> String {
    if stored.trim().is_empty() {
        DEFAULT_TRACK_LANGUAGE.to_owned()
    } else {
        stored
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayerSettings {
    pub subtitle_mode: SubtitleMode,
    pub subtitle_scale_percent: u8,
    pub subtitle_language: String,
    pub audio_language: String,
    pub volume: u8,
    pub speed_percent: u16,
    pub binge: Option<BingeSettings>,
    pub force_opengl: Option<bool>,
    pub show_video_details: bool,
    #[serde(default)]
    pub style: PlayerStyle,
    #[serde(default = "default_pause_screen")]
    pub pause_screen: bool,
}

const fn default_pause_screen() -> bool {
    true
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            subtitle_mode: SubtitleMode::default(),
            subtitle_scale_percent: 100,
            subtitle_language: DEFAULT_TRACK_LANGUAGE.to_owned(),
            audio_language: DEFAULT_TRACK_LANGUAGE.to_owned(),
            volume: 100,
            speed_percent: 100,
            binge: None,
            force_opengl: None,
            show_video_details: false,
            style: PlayerStyle::default(),
            pause_screen: default_pause_screen(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct BingeSettings {
    pub auto_skip_intro: bool,
    pub auto_skip_recap: bool,
    pub auto_skip_credits: bool,
    pub auto_play_next: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ShortcutOverride {
    pub binding: String,
    pub chord: KeyBinding,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct KeyBinding {
    pub key: String,
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}
