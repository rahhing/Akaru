use super::{Block, Style};

pub(super) const STYLE: Style = Style {
    key: "floating",
    name: "Floating",
    line: "A card with its neighbours peeking in",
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
    ..Style::PLAIN
};
