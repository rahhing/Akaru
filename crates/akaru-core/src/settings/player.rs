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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayerSettings {
    pub subtitles_enabled: bool,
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
            subtitles_enabled: true,
            subtitle_scale_percent: 100,
            subtitle_language: String::new(),
            audio_language: String::new(),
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
