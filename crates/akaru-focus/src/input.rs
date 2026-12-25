use crate::graph::{Axis, Direction};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    DirectionalPad,
    Gamepad,
    Remote,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    NumpadEnter,
    Select,
    Space,
    Tab,
    Escape,
    GoBack,
    BrowserBack,
    ContextMenu,
    GameA,
    GameB,
    GameX,
    MediaPlayPause,
    Other,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Phase {
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub device: Device,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnedAxes {
    pub horizontal: bool,
    pub vertical: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteContext {
    pub tv: bool,
    pub owned: OwnedAxes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Move(Direction),
    Activate,
    Back,
    Dismiss,
    Menu,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Routed {
    pub intent: Option<Intent>,
    pub reveals_focus: bool,
}

impl Routed {
    pub fn begins(&self) -> bool {
        self.reveals_focus && matches!(self.intent, Some(Intent::Move(_) | Intent::Activate))
    }
}

impl KeyEvent {
    pub const fn press(key: Key, device: Device) -> Self {
        Self {
            key,
            device,
            phase: Phase::Press,
        }
    }
}

impl OwnedAxes {
    pub const NONE: Self = Self {
        horizontal: false,
        vertical: false,
    };
    pub const BOTH: Self = Self {
        horizontal: true,
        vertical: true,
    };
    pub const HORIZONTAL: Self = Self {
        horizontal: true,
        vertical: false,
    };

    pub const fn owns(self, direction: Direction) -> bool {
        match direction.axis() {
            Axis::Horizontal => self.horizontal,
            Axis::Vertical => self.vertical,
        }
    }
}

impl Key {
    const fn direction(self) -> Option<Direction> {
        match self {
            Self::Up => Some(Direction::Up),
            Self::Down => Some(Direction::Down),
            Self::Left => Some(Direction::Left),
            Self::Right => Some(Direction::Right),
            _ => None,
        }
    }
}

pub fn route(event: KeyEvent, context: RouteContext) -> Routed {
    if event.phase == Phase::Release {
        return Routed::default();
    }

    if let Some(direction) = event.key.direction() {
        let traverses = !context.owned.owns(direction);

        return Routed {
            intent: traverses.then_some(Intent::Move(direction)),
            reveals_focus: traverses && event.phase == Phase::Press,
        };
    }

    if event.phase == Phase::Repeat {
        return Routed::default();
    }

    let from_keyboard = event.device == Device::Keyboard;

    match event.key {
        Key::Enter | Key::NumpadEnter => Routed {
            intent: Some(Intent::Activate),
            reveals_focus: !from_keyboard || context.tv,
        },
        Key::Select | Key::GameA => Routed {
            intent: Some(Intent::Activate),
            reveals_focus: true,
        },
        Key::Escape => Routed {
            intent: Some(if from_keyboard {
                Intent::Dismiss
            } else {
                Intent::Back
            }),
            reveals_focus: !from_keyboard,
        },
        Key::GoBack | Key::GameB => Routed {
            intent: Some(Intent::Back),
            reveals_focus: !from_keyboard,
        },
        Key::BrowserBack => Routed {
            intent: Some(Intent::Back),
            reveals_focus: false,
        },
        Key::ContextMenu | Key::GameX => Routed {
            intent: Some(Intent::Menu),
            reveals_focus: true,
        },
        Key::Tab => Routed {
            intent: None,
            reveals_focus: true,
        },
        _ => Routed::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: RouteContext = RouteContext {
        tv: false,
        owned: OwnedAxes::NONE,
    };
    const TV: RouteContext = RouteContext {
        tv: true,
        owned: OwnedAxes::NONE,
    };

    fn reveals(key: Key, device: Device, context: RouteContext) -> bool {
        route(KeyEvent::press(key, device), context).reveals_focus
    }

    #[test]
    fn navigation_keys_reveal_focus_off_tv() {
        let revealing = [
            (Key::Tab, Device::Keyboard),
            (Key::ContextMenu, Device::Keyboard),
            (Key::GameX, Device::Gamepad),
            (Key::Select, Device::DirectionalPad),
            (Key::Select, Device::Keyboard),
            (Key::GameA, Device::Gamepad),
            (Key::GameB, Device::Gamepad),
            (Key::GoBack, Device::Remote),
            (Key::Enter, Device::Gamepad),
            (Key::Escape, Device::DirectionalPad),
        ];

        for (key, device) in revealing {
            assert!(reveals(key, device, DESKTOP), "{key:?} from {device:?}");
        }
    }

    #[test]
    fn only_a_direction_or_a_choice_begins_on_a_page_without_focus() {
        let begins = |key, device| route(KeyEvent::press(key, device), DESKTOP).begins();

        assert!(begins(Key::Down, Device::Keyboard));
        assert!(begins(Key::Left, Device::Gamepad));
        assert!(begins(Key::GameA, Device::Gamepad));

        assert!(!begins(Key::Enter, Device::Keyboard));
        assert!(!begins(Key::GameB, Device::Gamepad));
        assert!(!begins(Key::GameX, Device::Gamepad));
        assert!(!begins(Key::Tab, Device::Keyboard));
    }

    #[test]
    fn typing_keys_do_not_reveal_focus_off_tv() {
        let quiet = [
            Key::Enter,
            Key::NumpadEnter,
            Key::Escape,
            Key::GoBack,
            Key::BrowserBack,
            Key::Space,
            Key::Other,
            Key::MediaPlayPause,
        ];

        for key in quiet {
            assert!(!reveals(key, Device::Keyboard, DESKTOP), "{key:?}");
        }
    }

    #[test]
    fn only_a_press_reveals_focus() {
        let release = KeyEvent {
            phase: Phase::Release,
            ..KeyEvent::press(Key::Tab, Device::Keyboard)
        };
        let repeat = KeyEvent {
            phase: Phase::Repeat,
            ..KeyEvent::press(Key::Down, Device::Keyboard)
        };

        assert_eq!(route(release, DESKTOP), Routed::default());
        assert!(!route(repeat, DESKTOP).reveals_focus);
        assert_eq!(
            route(repeat, DESKTOP).intent,
            Some(Intent::Move(Direction::Down))
        );
    }

    #[test]
    fn a_remote_ok_sent_as_keyboard_enter_reveals_focus_on_tv() {
        assert!(reveals(Key::Enter, Device::Keyboard, TV));
        assert!(reveals(Key::NumpadEnter, Device::Keyboard, TV));
        assert!(!reveals(Key::Escape, Device::Keyboard, TV));
    }

    #[test]
    fn escape_from_a_keyboard_dismisses_and_from_a_remote_goes_back() {
        let keyboard = route(KeyEvent::press(Key::Escape, Device::Keyboard), DESKTOP);
        let remote = route(KeyEvent::press(Key::Escape, Device::Remote), TV);

        assert_eq!(keyboard.intent, Some(Intent::Dismiss));
        assert_eq!(remote.intent, Some(Intent::Back));
    }

    #[test]
    fn a_control_that_owns_arrows_keeps_them() {
        let owning = RouteContext {
            tv: false,
            owned: OwnedAxes::BOTH,
        };
        let down = route(KeyEvent::press(Key::Down, Device::Keyboard), owning);

        assert_eq!(down, Routed::default());
        assert!(reveals(Key::Select, Device::Keyboard, owning));
    }

    #[test]
    fn a_control_can_own_one_axis_and_leave_the_other_to_traversal() {
        let slider = RouteContext {
            tv: false,
            owned: OwnedAxes::HORIZONTAL,
        };

        assert_eq!(
            route(KeyEvent::press(Key::Left, Device::Keyboard), slider).intent,
            None
        );
        assert_eq!(
            route(KeyEvent::press(Key::Up, Device::Keyboard), slider).intent,
            Some(Intent::Move(Direction::Up))
        );
    }
}
