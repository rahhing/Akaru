use satra_focus::{Device, Key, KeyEvent, Phase, Routed, route};
use satra_player::keymap::{Key as PlayerKey, KeyChord, Modifiers};
use slint::platform::Key as SlintKey;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pressed {
    pub text: String,
    pub repeat: bool,
    pub modifiers: Modifiers,
}

const FOCUS_KEYS: [(SlintKey, Key); 10] = [
    (SlintKey::UpArrow, Key::Up),
    (SlintKey::DownArrow, Key::Down),
    (SlintKey::LeftArrow, Key::Left),
    (SlintKey::RightArrow, Key::Right),
    (SlintKey::Return, Key::Enter),
    (SlintKey::Escape, Key::Escape),
    (SlintKey::Tab, Key::Tab),
    (SlintKey::Space, Key::Space),
    (SlintKey::Menu, Key::ContextMenu),
    (SlintKey::Back, Key::GoBack),
];

const PLAYER_KEYS: [(SlintKey, PlayerKey); 9] = [
    (SlintKey::LeftArrow, PlayerKey::Left),
    (SlintKey::RightArrow, PlayerKey::Right),
    (SlintKey::UpArrow, PlayerKey::Up),
    (SlintKey::DownArrow, PlayerKey::Down),
    (SlintKey::Home, PlayerKey::Home),
    (SlintKey::End, PlayerKey::End),
    (SlintKey::Escape, PlayerKey::Escape),
    (SlintKey::Return, PlayerKey::Enter),
    (SlintKey::Space, PlayerKey::Space),
];

impl Pressed {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            repeat: false,
            modifiers: Modifiers::default(),
        }
    }

    pub fn character(&self) -> Option<char> {
        let mut characters = self.text.chars();

        match (characters.next(), characters.next()) {
            (Some(character), None) => Some(character),
            _ => None,
        }
    }

    pub fn focus_key(&self) -> Key {
        self.character()
            .and_then(|character| {
                FOCUS_KEYS
                    .iter()
                    .find(|(special, _)| char::from(*special) == character)
                    .map(|(_, key)| *key)
            })
            .unwrap_or(Key::Other)
    }

    pub fn routed(&self) -> Routed {
        let phase = if self.repeat {
            Phase::Repeat
        } else {
            Phase::Press
        };

        route(
            KeyEvent {
                key: self.focus_key(),
                device: Device::Keyboard,
                phase,
            },
            Default::default(),
        )
    }

    pub fn chord(&self) -> Option<KeyChord> {
        let character = self.character()?;
        let key = PLAYER_KEYS
            .iter()
            .find(|(special, _)| char::from(*special) == character)
            .map_or(PlayerKey::Character(character), |(_, key)| *key);

        Some(KeyChord {
            key,
            modifiers: self.modifiers,
        })
    }

    pub fn is_history_back(&self) -> bool {
        self.modifiers.alt && self.character() == Some(char::from(SlintKey::LeftArrow))
    }

    pub fn is_history_forward(&self) -> bool {
        self.modifiers.alt && self.character() == Some(char::from(SlintKey::RightArrow))
    }
}

pub fn named(name: &str) -> Option<String> {
    let key = match name.trim() {
        "up" => SlintKey::UpArrow,
        "down" => SlintKey::DownArrow,
        "left" => SlintKey::LeftArrow,
        "right" => SlintKey::RightArrow,
        "enter" => SlintKey::Return,
        "escape" => SlintKey::Escape,
        "tab" => SlintKey::Tab,
        "space" => SlintKey::Space,
        single if single.chars().count() == 1 => return Some(single.to_owned()),
        _ => return None,
    };

    Some(char::from(key).into())
}

#[cfg(test)]
mod tests {
    use satra_focus::{Direction, Intent};

    use super::*;

    fn special(key: SlintKey) -> Pressed {
        Pressed::plain(String::from(char::from(key)))
    }

    #[test]
    fn arrows_route_to_moves() {
        assert_eq!(special(SlintKey::UpArrow).focus_key(), Key::Up);
        assert_eq!(
            special(SlintKey::LeftArrow).routed().intent,
            Some(Intent::Move(Direction::Left))
        );
        assert_eq!(Pressed::plain("ab").focus_key(), Key::Other);
    }

    #[test]
    fn escape_dismisses_and_tab_reveals_focus() {
        let escape = special(SlintKey::Escape).routed();
        let tab = special(SlintKey::Tab).routed();

        assert_eq!(escape.intent, Some(Intent::Dismiss));
        assert!(tab.reveals_focus);
        assert_eq!(tab.intent, None);
    }

    #[test]
    fn player_chords_keep_letters_and_specials() {
        let left = special(SlintKey::LeftArrow).chord();
        let letter = Pressed::plain("d").chord();

        assert_eq!(left.map(|chord| chord.key), Some(PlayerKey::Left));
        assert_eq!(
            letter.map(|chord| chord.key),
            Some(PlayerKey::Character('d'))
        );
        assert_eq!(Pressed::plain("").chord(), None);
    }

    #[test]
    fn alt_arrows_walk_history() {
        let mut pressed = special(SlintKey::LeftArrow);

        assert!(!pressed.is_history_back());

        pressed.modifiers.alt = true;

        assert!(pressed.is_history_back());
        assert!(!pressed.is_history_forward());
    }

    #[test]
    fn named_keys_cover_the_screenshot_script() {
        assert_eq!(named("enter"), Some(char::from(SlintKey::Return).into()));
        assert_eq!(named("bogus"), None);
        assert_eq!(named("p"), Some("p".to_owned()));
    }
}
