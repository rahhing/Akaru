use akaru_app::settings::HomeStyle;

use super::{Block, Style, stacked, usual};
use crate::HomeLook;

pub(super) const STYLE: Style = Style {
    choice: HomeStyle::BigType,
    look: HomeLook::BigType,
    name: "Big type",
    line: "Titles as huge words",
    preview: &[
        Block(6.0, 12.0, 62.0, 14.0, 0.76),
        Block(6.0, 33.0, 48.0, 14.0, 0.26),
        Block(6.0, 54.0, 70.0, 14.0, 0.26),
        Block(6.0, 75.0, 40.0, 14.0, 0.26),
    ],
    order: stacked,
    step: usual,
};
