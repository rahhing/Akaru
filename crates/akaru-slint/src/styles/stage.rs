use super::{Block, Style};

pub(super) const STYLE: Style = Style {
    key: "stage",
    name: "Stage",
    line: "One row in the middle, the rest waits",
    preview: &[
        Block(0.0, 0.0, 100.0, 100.0, 0.07),
        Block(4.0, 32.0, 12.0, 40.0, 0.24),
        Block(18.0, 32.0, 40.0, 40.0, 0.52),
        Block(60.0, 32.0, 12.0, 40.0, 0.24),
        Block(74.0, 32.0, 12.0, 40.0, 0.24),
        Block(88.0, 32.0, 12.0, 40.0, 0.24),
        Block(18.0, 80.0, 24.0, 5.0, 0.6),
    ],
    title_form: "cinema",
    ..Style::PLAIN
};
