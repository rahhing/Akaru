use super::{Block, Look, Style};
use crate::{HeadingForm, TitleForm, navigation_look::THUMB};

pub(super) const STYLE: Style = Style {
    key: "floating",
    name: "Floating",
    line: "A card between its neighbours",
    preview: &[
        Block(0.0, 14.0, 3.0, 42.0, 0.16),
        Block(5.0, 14.0, 90.0, 42.0, 0.42),
        Block(97.0, 14.0, 3.0, 42.0, 0.16),
        Block(5.0, 66.0, 17.0, 26.0, 0.24),
        Block(24.0, 66.0, 17.0, 26.0, 0.24),
        Block(43.0, 66.0, 17.0, 26.0, 0.24),
        Block(62.0, 66.0, 17.0, 26.0, 0.24),
        Block(81.0, 66.0, 14.0, 26.0, 0.24),
    ],
    phone: Some(&DECK),
    ..Style::PLAIN
};

const DECK: Style = Style {
    key: "floating",
    name: "Deck",
    line: "Cards to swipe through",
    preview: &[
        Block(26.0, 8.0, 48.0, 58.0, 0.42),
        Block(14.0, 12.0, 9.0, 50.0, 0.18),
        Block(77.0, 12.0, 9.0, 50.0, 0.18),
        Block(26.0, 74.0, 15.0, 18.0, 0.24),
        Block(43.0, 74.0, 15.0, 18.0, 0.24),
        Block(60.0, 74.0, 14.0, 18.0, 0.24),
    ],
    look: Look {
        heading: HeadingForm::Masthead,
        title_form: TitleForm::Card,
        ..Look::FLOATING
    },
    navigation: Some(THUMB),
    ..Style::PLAIN
};
