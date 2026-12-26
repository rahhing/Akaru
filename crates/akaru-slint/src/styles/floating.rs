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
    phone: Some(&FULL_PICTURE),
    ..Style::PLAIN
};

const FULL_PICTURE: Style = Style {
    key: "floating",
    name: "Full picture",
    line: "One picture up to the edges",
    preview: &[
        Block(20.0, 0.0, 60.0, 64.0, 0.42),
        Block(20.0, 70.0, 28.0, 15.0, 0.24),
        Block(52.0, 70.0, 28.0, 15.0, 0.24),
        Block(26.0, 90.0, 48.0, 6.0, 0.3),
    ],
    look: Look {
        heading: HeadingForm::Masthead,
        title_form: TitleForm::Cover,
        ..Look::FLOATING
    },
    navigation: Some(THUMB),
    ..Style::PLAIN
};
