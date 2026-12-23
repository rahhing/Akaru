use super::{Block, Look, Style};
use crate::{BackdropForm, EpisodeForm, LiftForm, PlayerForm, SurfaceForm, TabForm, TitleForm};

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
    look: Look {
        card_corner: 16.0,
        row_corner: 14.0,
        surface: SurfaceForm::Bare,
        tabs: TabForm::Word,
        page_size: 34.0,
        section_size: 24.0,
        spacing: 1.2,
        page_margin: 1.2,
        grid_gap: 28.0,
        row_height: 68.0,
        card_size: 1.3,
        lift: LiftForm::Rise,
        episodes: EpisodeForm::Cards,
        backdrop: BackdropForm::Full,
        title_form: TitleForm::Cinema,
        player_form: PlayerForm::Floating,
        ..Look::FLOATING
    },
    ..Style::PLAIN
};
