use super::{Block, Style};

pub(super) const STYLE: Style = Style {
    key: "cinema",
    name: "Cinema",
    line: "One picture fills the window",
    preview: &[
        Block(0.0, 0.0, 100.0, 100.0, 0.2),
        Block(6.0, 44.0, 44.0, 12.0, 0.72),
        Block(6.0, 62.0, 30.0, 4.0, 0.34),
        Block(6.0, 74.0, 13.0, 9.0, 0.72),
        Block(6.0, 92.0, 20.0, 8.0, 0.34),
        Block(28.0, 92.0, 20.0, 8.0, 0.34),
        Block(50.0, 92.0, 20.0, 8.0, 0.34),
        Block(72.0, 92.0, 20.0, 8.0, 0.34),
    ],
    title_form: "cinema",
    ..Style::PLAIN
};
