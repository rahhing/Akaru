use std::time::Duration;

use crate::{
    command::{PlayerCommand, SeekMode, SeekTarget},
    markers::{MarkerKind, active_marker},
    snapshot::PlayerSnapshot,
    tracks::TrackKind,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Space,
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct KeyChord {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyChord {
    pub const fn plain(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers {
                shift: false,
                control: false,
                alt: false,
                meta: false,
            },
        }
    }

    pub const fn shifted(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers {
                shift: true,
                control: false,
                alt: false,
                meta: false,
            },
        }
    }

    pub fn normalized(self) -> Self {
        match self.key {
            Key::Character(character) => {
                let lower = character.to_ascii_lowercase();
                let shift = self.modifiers.shift && !character.is_ascii_alphabetic();
                Self {
                    key: Key::Character(lower),
                    modifiers: Modifiers {
                        shift,
                        ..self.modifiers
                    },
                }
            }
            _ => self,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum PlayerAction {
    TogglePause,
    SeekBackwardShort,
    SeekForwardShort,
    SeekBackwardLong,
    SeekForwardLongOrSkip,
    PreviousChapter,
    NextChapter,
    VolumeUp,
    VolumeDown,
    VolumeBoostUp,
    VolumeBoostDown,
    ToggleMute,
    CycleSubtitle,
    CycleAudio,
    ToggleShader,
    PreviousEpisode,
    NextEpisode,
    ToggleFullscreen,
    TogglePictureInPicture,
    SpeedDown,
    SpeedUp,
    Screenshot,
    CharacterStrip,
    Statistics,
    SeekStart,
    SeekEnd,
    SeekPercent(u8),
    FrameBackStep,
    FrameStep,
    Escape,
}

pub const SHORT_SEEK: f64 = 2.0;
pub const LONG_SEEK: f64 = 30.0;
pub const VOLUME_STEP: f64 = 5.0;
pub const SPEED_STEP: f64 = 0.1;
pub const BOOST_LIMIT: f64 = 200.0;

pub fn default_player_bindings() -> Vec<(KeyChord, PlayerAction)> {
    let character = |value: char| KeyChord::plain(Key::Character(value));
    let mut bindings = vec![
        (KeyChord::plain(Key::Space), PlayerAction::TogglePause),
        (KeyChord::plain(Key::Enter), PlayerAction::TogglePause),
        (KeyChord::plain(Key::Left), PlayerAction::SeekBackwardShort),
        (KeyChord::plain(Key::Right), PlayerAction::SeekForwardShort),
        (character('a'), PlayerAction::SeekBackwardLong),
        (character('d'), PlayerAction::SeekForwardLongOrSkip),
        (character('q'), PlayerAction::PreviousChapter),
        (character('e'), PlayerAction::NextChapter),
        (KeyChord::plain(Key::Up), PlayerAction::VolumeUp),
        (KeyChord::plain(Key::Down), PlayerAction::VolumeDown),
        (KeyChord::shifted(Key::Up), PlayerAction::VolumeBoostUp),
        (KeyChord::shifted(Key::Down), PlayerAction::VolumeBoostDown),
        (character('m'), PlayerAction::ToggleMute),
        (character('j'), PlayerAction::CycleSubtitle),
        (character('k'), PlayerAction::CycleAudio),
        (character('g'), PlayerAction::ToggleShader),
        (character('b'), PlayerAction::PreviousEpisode),
        (character('n'), PlayerAction::NextEpisode),
        (character('f'), PlayerAction::ToggleFullscreen),
        (character('p'), PlayerAction::TogglePictureInPicture),
        (character('['), PlayerAction::SpeedDown),
        (character(']'), PlayerAction::SpeedUp),
        (character('i'), PlayerAction::Screenshot),
        (character('h'), PlayerAction::CharacterStrip),
        (character('z'), PlayerAction::Statistics),
        (KeyChord::plain(Key::Home), PlayerAction::SeekStart),
        (KeyChord::plain(Key::End), PlayerAction::SeekEnd),
        (character(','), PlayerAction::FrameBackStep),
        (character('.'), PlayerAction::FrameStep),
        (KeyChord::plain(Key::Escape), PlayerAction::Escape),
    ];

    for digit in 0..=9u8 {
        bindings.push((
            character(char::from(b'0' + digit)),
            PlayerAction::SeekPercent(digit * 10),
        ));
    }
    bindings
}

pub struct PlayerKeymap {
    bindings: Vec<(KeyChord, PlayerAction)>,
}

impl Default for PlayerKeymap {
    fn default() -> Self {
        Self {
            bindings: default_player_bindings(),
        }
    }
}

impl PlayerKeymap {
    pub fn with_bindings(bindings: Vec<(KeyChord, PlayerAction)>) -> Self {
        Self { bindings }
    }

    pub fn rebind(&mut self, chord: KeyChord, action: PlayerAction) {
        let chord = chord.normalized();

        self.bindings
            .retain(|(existing, bound)| *existing != chord && *bound != action);
        self.bindings.push((chord, action));
    }

    pub fn resolve(&self, chord: KeyChord) -> Option<PlayerAction> {
        let chord = chord.normalized();
        self.bindings
            .iter()
            .find(|(bound, _)| *bound == chord)
            .map(|(_, action)| *action)
    }
}

fn relative(seconds: f64) -> PlayerCommand {
    PlayerCommand::Seek {
        target: SeekTarget::Relative(seconds),
        mode: SeekMode::Exact,
    }
}

impl PlayerAction {
    pub fn player_command(self, snapshot: &PlayerSnapshot) -> Option<PlayerCommand> {
        let command = match self {
            Self::TogglePause => PlayerCommand::TogglePause,
            Self::SeekBackwardShort => relative(-SHORT_SEEK),
            Self::SeekForwardShort => relative(SHORT_SEEK),
            Self::SeekBackwardLong => relative(-LONG_SEEK),
            Self::SeekForwardLongOrSkip => {
                match active_marker(&snapshot.markers, snapshot.position) {
                    Some(marker)
                        if matches!(marker.kind, MarkerKind::Intro | MarkerKind::Credits) =>
                    {
                        PlayerCommand::SkipMarker
                    }
                    _ => relative(LONG_SEEK),
                }
            }
            Self::PreviousChapter => PlayerCommand::PreviousChapter,
            Self::NextChapter => PlayerCommand::NextChapter,
            Self::VolumeUp => PlayerCommand::AdjustVolume(VOLUME_STEP),
            Self::VolumeDown => PlayerCommand::AdjustVolume(-VOLUME_STEP),
            Self::VolumeBoostUp => {
                PlayerCommand::SetVolumeBoost((snapshot.volume + VOLUME_STEP).min(BOOST_LIMIT))
            }
            Self::VolumeBoostDown => {
                PlayerCommand::SetVolumeBoost((snapshot.volume - VOLUME_STEP).max(0.0))
            }
            Self::ToggleMute => PlayerCommand::ToggleMute,
            Self::CycleSubtitle => PlayerCommand::CycleTrack(TrackKind::Subtitle),
            Self::CycleAudio => PlayerCommand::CycleTrack(TrackKind::Audio),
            Self::SpeedDown => PlayerCommand::AdjustSpeed(-SPEED_STEP),
            Self::SpeedUp => PlayerCommand::AdjustSpeed(SPEED_STEP),
            Self::SeekStart => PlayerCommand::Seek {
                target: SeekTarget::Absolute(Duration::ZERO),
                mode: SeekMode::Exact,
            },
            Self::SeekEnd => PlayerCommand::Seek {
                target: SeekTarget::Percent(100.0),
                mode: SeekMode::Keyframe,
            },
            Self::SeekPercent(percent) => PlayerCommand::Seek {
                target: SeekTarget::Percent(f64::from(percent)),
                mode: SeekMode::Keyframe,
            },
            Self::FrameBackStep => PlayerCommand::FrameBackStep,
            Self::FrameStep => PlayerCommand::FrameStep,
            Self::PreviousEpisode
            | Self::NextEpisode
            | Self::ToggleFullscreen
            | Self::TogglePictureInPicture
            | Self::Screenshot
            | Self::CharacterStrip
            | Self::ToggleShader
            | Self::Statistics
            | Self::Escape => return None,
        };
        Some(command)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{markers::Marker, snapshot::SessionId};

    #[test]
    fn every_documented_key_is_bound_once() {
        let bindings = default_player_bindings();

        let unique: std::collections::HashSet<KeyChord> =
            bindings.iter().map(|(chord, _)| *chord).collect();

        assert_eq!(bindings.len(), 40);
        assert_eq!(unique.len(), bindings.len());
        assert!(bindings.contains(&(
            KeyChord::plain(Key::Character('g')),
            PlayerAction::ToggleShader
        )));
    }

    #[test]
    fn letters_ignore_shift_and_case() {
        let keymap = PlayerKeymap::default();

        let upper = keymap.resolve(KeyChord::shifted(Key::Character('M')));
        let shifted_arrow = keymap.resolve(KeyChord::shifted(Key::Up));

        assert_eq!(upper, Some(PlayerAction::ToggleMute));
        assert_eq!(shifted_arrow, Some(PlayerAction::VolumeBoostUp));
    }

    #[test]
    fn d_skips_an_opening_but_seeks_elsewhere() {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        snapshot.markers = Arc::from(vec![Marker::new(
            MarkerKind::Intro,
            Duration::from_secs(10),
            Duration::from_secs(100),
        )]);
        snapshot.position = Duration::from_secs(20);

        let inside = PlayerAction::SeekForwardLongOrSkip.player_command(&snapshot);

        snapshot.position = Duration::from_secs(200);

        let outside = PlayerAction::SeekForwardLongOrSkip.player_command(&snapshot);

        assert_eq!(inside, Some(PlayerCommand::SkipMarker));
        assert_eq!(outside, Some(relative(LONG_SEEK)));
    }

    #[test]
    fn digits_jump_to_tenths() {
        let keymap = PlayerKeymap::default();

        let seven = keymap.resolve(KeyChord::plain(Key::Character('7')));

        assert_eq!(seven, Some(PlayerAction::SeekPercent(70)));
    }

    #[test]
    fn rebinding_replaces_the_old_chord() {
        let mut keymap = PlayerKeymap::default();

        keymap.rebind(
            KeyChord::plain(Key::Character('x')),
            PlayerAction::ToggleMute,
        );

        assert_eq!(keymap.resolve(KeyChord::plain(Key::Character('m'))), None);
        assert_eq!(
            keymap.resolve(KeyChord::plain(Key::Character('x'))),
            Some(PlayerAction::ToggleMute)
        );
    }
}
