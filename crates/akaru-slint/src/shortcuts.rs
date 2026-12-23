use akaru_app::settings::{KeyBinding, ShortcutOverride};
use akaru_player::keymap::{Key, KeyChord, Modifiers, PlayerAction, default_player_bindings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalAction {
    HistoryBack,
    HistoryForward,
    Spotlight,
    SpotlightAlternate,
    SpotlightSearch,
    AdvancedSearch,
}

pub const ADVANCED_KEY: &str = if cfg!(target_os = "macos") {
    "⌘ E"
} else {
    "Ctrl E"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Global(GlobalAction),
    Player(PlayerAction),
}

impl Action {
    pub fn works(self) -> bool {
        !matches!(
            self,
            Self::Player(
                PlayerAction::Screenshot | PlayerAction::CharacterStrip | PlayerAction::Statistics
            )
        )
    }
}

pub struct Binding {
    pub id: String,
    pub label: String,
    pub action: Action,
    pub default: KeyChord,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShortcutError {
    #[error("Unknown shortcut {0}")]
    Unknown(String),
    #[error("{0} is already assigned to {1}")]
    Conflict(String, String),
    #[error("Press a key with any modifiers you want to use")]
    UnsupportedKey,
}

pub fn bindings() -> impl Iterator<Item = Binding> {
    use GlobalAction::*;

    let history = Modifiers {
        alt: !cfg!(target_os = "macos"),
        control: cfg!(target_os = "macos"),
        ..Default::default()
    };
    let globals = [
        (
            "history-back",
            "Go back",
            HistoryBack,
            if cfg!(target_os = "macos") {
                Key::Character('[')
            } else {
                Key::Left
            },
        ),
        (
            "history-forward",
            "Go forward",
            HistoryForward,
            if cfg!(target_os = "macos") {
                Key::Character(']')
            } else {
                Key::Right
            },
        ),
    ]
    .into_iter()
    .map(move |(id, label, action, key)| Binding {
        id: id.into(),
        label: label.into(),
        action: Action::Global(action),
        default: KeyChord {
            key,
            modifiers: history,
        },
    });
    let spotlight = [
        (
            "spotlight",
            "Open Spotlight",
            Spotlight,
            KeyChord {
                key: Key::Character('j'),
                modifiers: Modifiers {
                    control: !cfg!(target_os = "macos"),
                    meta: cfg!(target_os = "macos"),
                    ..Default::default()
                },
            },
        ),
        (
            "spotlight-alternate",
            "Open Spotlight (second key)",
            SpotlightAlternate,
            KeyChord::plain(Key::Character('q')),
        ),
        (
            "spotlight-search",
            "Search in Spotlight",
            SpotlightSearch,
            KeyChord::plain(Key::Character('s')),
        ),
        (
            "advanced-search",
            "Open advanced search",
            AdvancedSearch,
            KeyChord {
                key: Key::Character('e'),
                modifiers: Modifiers {
                    control: !cfg!(target_os = "macos"),
                    meta: cfg!(target_os = "macos"),
                    ..Default::default()
                },
            },
        ),
    ]
    .into_iter()
    .map(|(id, label, action, default)| Binding {
        id: id.into(),
        label: label.into(),
        action: Action::Global(action),
        default,
    });
    let player = default_player_bindings()
        .into_iter()
        .map(|(default, action)| {
            use PlayerAction::*;

            let label = match action {
                TogglePause if default.key == Key::Enter => "Play or pause (second key)",
                TogglePause => "Play or pause",
                SeekBackwardShort => "Back 2 seconds",
                SeekForwardShort => "Forward 2 seconds",
                SeekBackwardLong => "Back 30 seconds",
                SeekForwardLongOrSkip => "Forward 30 seconds, or skip an intro or credits",
                PreviousChapter => "Previous chapter",
                NextChapter => "Next chapter",
                VolumeUp => "Volume up",
                VolumeDown => "Volume down",
                VolumeBoostUp => "Volume up (second key)",
                VolumeBoostDown => "Volume down (second key)",
                ToggleMute => "Mute",
                CycleSubtitle => "Next subtitle track",
                CycleAudio => "Next audio track",
                ToggleShader => "Turn the shader on or off",
                PreviousEpisode => "Previous episode",
                NextEpisode => "Next episode",
                ToggleFullscreen => "Full screen",
                TogglePictureInPicture => "Picture in picture",
                ToggleEpisodes => "Episode list",
                SpeedDown => "Decrease speed",
                SpeedUp => "Increase speed",
                Screenshot => "Take a screenshot",
                CharacterStrip => "Character strip",
                Statistics => "Playback statistics",
                SeekStart => "Jump to start",
                SeekEnd => "Jump to end",
                SeekPercent(_) => "Jump to percentage",
                FrameBackStep => "Previous frame",
                FrameStep => "Next frame",
                Escape => "Close player",
            };
            let id = match action {
                TogglePause if default.key == Key::Enter => "player.TogglePause.Enter".into(),
                SeekPercent(percent) => format!("player.SeekPercent.{percent}"),
                action => format!("player.{action:?}"),
            };
            let label = match action {
                SeekPercent(percent) => format!("Jump to {percent}%"),
                _ => label.into(),
            };

            Binding {
                id,
                label,
                action: Action::Player(action),
                default,
            }
        });

    globals.chain(spotlight).chain(player)
}

impl Binding {
    pub fn chord(&self, overrides: &[ShortcutOverride]) -> KeyChord {
        overrides
            .iter()
            .find(|item| item.binding == self.id)
            .and_then(|item| to_chord(&item.chord))
            .unwrap_or(self.default)
    }
}

fn encode(key: Key) -> String {
    match key {
        Key::Character(character) => character.to_string(),
        Key::Space => "Space".into(),
        Key::Enter => "Enter".into(),
        Key::Escape => "Escape".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
    }
}

fn to_chord(binding: &KeyBinding) -> Option<KeyChord> {
    let key = match binding.key.as_str() {
        "Space" => Key::Space,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        key => {
            let mut chars = key.chars();

            let character = chars.next()?;

            if chars.next().is_some() || !character.is_ascii_graphic() {
                return None;
            }

            Key::Character(character.to_ascii_lowercase())
        }
    };

    Some(KeyChord {
        key,
        modifiers: Modifiers {
            shift: binding.shift,
            control: binding.control,
            alt: binding.alt,
            meta: binding.meta,
        },
    })
}

pub fn display(chord: KeyChord) -> String {
    let mut keys = Vec::new();

    for (enabled, label) in [
        (
            chord.modifiers.control,
            if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            },
        ),
        (chord.modifiers.alt, "Alt"),
        (chord.modifiers.shift, "Shift"),
        (
            chord.modifiers.meta,
            if cfg!(target_os = "macos") {
                "Ctrl"
            } else {
                "Super"
            },
        ),
    ] {
        if enabled {
            keys.push(label.to_owned());
        }
    }

    keys.push(encode(match chord.key {
        Key::Character(character) => Key::Character(character.to_ascii_uppercase()),
        key => key,
    }));
    keys.join("+")
}

fn normalized(mut chord: KeyChord) -> KeyChord {
    if let Key::Character(character) = chord.key {
        chord.key = Key::Character(character.to_ascii_lowercase());
    }

    chord
}

pub fn active(
    bindings: &[Binding],
    overrides: &[ShortcutOverride],
    chord: KeyChord,
    player: bool,
) -> Option<Action> {
    let chord = normalized(chord);

    bindings
        .iter()
        .rev()
        .filter(|binding| player || matches!(binding.action, Action::Global(_)))
        .find(|binding| binding.chord(overrides) == chord)
        .map(|binding| binding.action)
}

pub fn player_bindings(overrides: &[ShortcutOverride]) -> Vec<(KeyChord, PlayerAction)> {
    bindings()
        .filter_map(|binding| match binding.action {
            Action::Player(action) => Some((binding.chord(overrides), action)),
            Action::Global(_) => None,
        })
        .collect()
}

pub fn rebind(
    overrides: &mut Vec<ShortcutOverride>,
    id: &str,
    chord: KeyChord,
) -> Result<(), ShortcutError> {
    let chord = normalized(chord);
    let known: Vec<_> = bindings().collect();
    let target = known
        .iter()
        .find(|binding| binding.id == id)
        .ok_or_else(|| ShortcutError::Unknown(id.to_owned()))?;
    let encoded = KeyBinding {
        key: encode(chord.key),
        shift: chord.modifiers.shift,
        control: chord.modifiers.control,
        alt: chord.modifiers.alt,
        meta: chord.modifiers.meta,
    };

    if to_chord(&encoded).is_none() {
        return Err(ShortcutError::UnsupportedKey);
    }

    if let Some(other) = known
        .iter()
        .find(|binding| binding.id != id && binding.chord(overrides) == chord)
    {
        return Err(ShortcutError::Conflict(display(chord), other.label.clone()));
    }

    overrides.retain(|binding| binding.binding != id);

    if chord != target.default {
        overrides.push(ShortcutOverride {
            binding: id.to_owned(),
            chord: encoded,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use akaru_player::keymap::{Key, KeyChord, Modifiers, PlayerAction};

    use super::{
        Action, GlobalAction, ShortcutError, active, bindings, display, player_bindings, rebind,
    };

    #[test]
    fn conflicting_player_keys_keep_the_old_binding() {
        let mut overrides = Vec::new();
        let key = KeyChord::plain(Key::Character('m'));

        let result = rebind(&mut overrides, "player.TogglePause", key);

        assert!(matches!(result, Err(ShortcutError::Conflict(_, _))));
        assert!(overrides.is_empty());
    }

    #[test]
    fn a_player_key_cannot_take_a_global_shortcut() {
        let definitions: Vec<_> = bindings().collect();
        let mut overrides = Vec::new();
        let history = definitions[0].default;

        let result = rebind(&mut overrides, "player.ToggleMute", history);

        assert!(matches!(result, Err(ShortcutError::Conflict(_, _))));
        assert!(overrides.is_empty());
    }

    #[test]
    fn the_platform_shortcut_walks_history_until_it_is_rebound() {
        let definitions: Vec<_> = bindings().collect();
        let mut overrides = Vec::new();
        let history = definitions[0].default;
        let alt_h = KeyChord {
            key: Key::Character('h'),
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::default()
            },
        };

        assert_eq!(
            display(history),
            if cfg!(target_os = "macos") {
                "⌘+["
            } else {
                "Alt+Left"
            }
        );
        assert_eq!(
            active(&definitions, &overrides, history, false),
            Some(Action::Global(GlobalAction::HistoryBack))
        );

        rebind(&mut overrides, "history-back", alt_h).unwrap();

        assert_eq!(active(&definitions, &overrides, history, false), None);
        assert_eq!(
            active(&definitions, &overrides, alt_h, false),
            Some(Action::Global(GlobalAction::HistoryBack))
        );
    }

    #[test]
    fn rebinding_moves_the_player_action_and_restoring_the_default_drops_the_override() {
        let mut overrides = Vec::new();
        let mute = KeyChord::plain(Key::Character('m'));
        let x = KeyChord::plain(Key::Character('x'));

        rebind(&mut overrides, "player.ToggleMute", x).unwrap();

        let keymap = player_bindings(&overrides);

        assert!(keymap.contains(&(x, PlayerAction::ToggleMute)));
        assert!(!keymap.contains(&(mute, PlayerAction::ToggleMute)));
        assert_eq!(overrides.len(), 1);

        rebind(&mut overrides, "player.ToggleMute", mute).unwrap();

        assert!(overrides.is_empty());
    }
}
