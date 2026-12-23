use akaru_app::settings::HomeStyle;

use super::{Block, Style, stacked, usual};
use crate::HomeLook;

pub(super) const STYLE: Style = Style {
    choice: HomeStyle::Poster,
    look: HomeLook::Poster,
    name: "Poster",
    line: "The cover beside the title, artwork behind",
    preview: &[
        Block(0.0, 0.0, 100.0, 62.0, 0.1),
        Block(6.0, 12.0, 17.0, 46.0, 0.5),
        Block(28.0, 24.0, 34.0, 9.0, 0.7),
        Block(28.0, 38.0, 46.0, 4.0, 0.3),
        Block(28.0, 48.0, 13.0, 8.0, 0.7),
        Block(6.0, 72.0, 16.0, 28.0, 0.24),
        Block(24.0, 72.0, 16.0, 28.0, 0.24),
        Block(42.0, 72.0, 16.0, 28.0, 0.24),
        Block(60.0, 72.0, 16.0, 28.0, 0.24),
        Block(78.0, 72.0, 16.0, 28.0, 0.24),
    ],
    order: stacked,
    step: usual,
};
