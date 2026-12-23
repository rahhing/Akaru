use akaru_app::settings::HomeStyle;

use super::{Block, Style, stacked, usual};
use crate::HomeLook;

pub(super) const STYLE: Style = Style {
    choice: HomeStyle::Today,
    look: HomeLook::Today,
    name: "Today",
    line: "What is on and where you were",
    preview: &[
        Block(5.0, 24.0, 90.0, 2.0, 0.4),
        Block(12.0, 12.0, 14.0, 20.0, 0.3),
        Block(34.0, 12.0, 14.0, 20.0, 0.3),
        Block(62.0, 12.0, 14.0, 20.0, 0.6),
        Block(5.0, 42.0, 44.0, 34.0, 0.42),
        Block(53.0, 42.0, 42.0, 9.0, 0.22),
        Block(53.0, 55.0, 42.0, 9.0, 0.22),
        Block(53.0, 68.0, 42.0, 8.0, 0.22),
        Block(5.0, 84.0, 90.0, 16.0, 0.2),
    ],
    order: stacked,
    step: usual,
};
