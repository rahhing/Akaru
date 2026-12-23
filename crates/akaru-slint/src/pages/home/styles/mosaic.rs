use akaru_app::settings::HomeStyle;

use super::{Block, Style, stacked, usual};
use crate::HomeLook;

pub(super) const STYLE: Style = Style {
    choice: HomeStyle::Mosaic,
    look: HomeLook::Mosaic,
    name: "Mosaic",
    line: "Everything at a glance in tiles",
    preview: &[
        Block(5.0, 10.0, 46.0, 50.0, 0.44),
        Block(53.0, 10.0, 20.0, 23.0, 0.24),
        Block(75.0, 10.0, 20.0, 50.0, 0.3),
        Block(53.0, 37.0, 20.0, 23.0, 0.24),
        Block(5.0, 65.0, 22.0, 27.0, 0.24),
        Block(29.0, 65.0, 22.0, 27.0, 0.3),
        Block(53.0, 65.0, 42.0, 27.0, 0.24),
    ],
    order: stacked,
    step: usual,
};
