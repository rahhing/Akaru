use super::{Block, Look, SEMIBOLD, Style};
use crate::{
    BackdropForm, CaptionForm, EpisodeForm, SurfaceForm, TabForm, TitleForm,
    navigation_look::TOP_LINE,
};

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
    look: Look {
        card_corner: 14.0,
        panel_corner: 22.0,
        row_corner: 14.0,
        surface: SurfaceForm::Bare,
        tabs: TabForm::Open,
        page_size: 40.0,
        page_weight: SEMIBOLD,
        page_tracking: -0.01,
        section_size: 20.0,
        spacing: 1.25,
        page_margin: 1.25,
        grid_gap: 28.0,
        row_height: 68.0,
        card_size: 1.15,
        caption: CaptionForm::Hover,
        episodes: EpisodeForm::Cards,
        backdrop: BackdropForm::Full,
        title_form: TitleForm::Cinema,
        ..Look::FLOATING
    },
    navigation: Some(TOP_LINE),
    ..Style::PLAIN
};
