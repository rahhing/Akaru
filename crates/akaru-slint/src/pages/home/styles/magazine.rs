use akaru_app::settings::HomeStyle;

use super::{Block, Style, stacked, usual};
use crate::HomeLook;

pub(super) const STYLE: Style = Style {
    choice: HomeStyle::Magazine,
    look: HomeLook::Magazine,
    name: "Magazine",
    line: "Like opening a good magazine",
    preview: &[
        Block(5.0, 10.0, 54.0, 42.0, 0.42),
        Block(63.0, 14.0, 30.0, 8.0, 0.7),
        Block(63.0, 27.0, 32.0, 4.0, 0.3),
        Block(63.0, 35.0, 28.0, 4.0, 0.3),
        Block(5.0, 62.0, 42.0, 30.0, 0.26),
        Block(51.0, 62.0, 44.0, 8.0, 0.22),
        Block(51.0, 73.0, 44.0, 8.0, 0.22),
        Block(51.0, 84.0, 44.0, 8.0, 0.22),
    ],
    order: stacked,
    step: usual,
};
