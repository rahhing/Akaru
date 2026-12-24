use super::{Block, Look, Style};
use crate::{
    BackdropForm, ControlForm, PlayerForm, TabForm, TitleForm,
    navigation_look::{THUMB, TOP_LINE},
};

pub(super) const STYLE: Style = Style {
    key: "poster",
    name: "Poster",
    line: "The cover beside the title",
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
    look: Look {
        card_corner: 8.0,
        panel_corner: 14.0,
        row_corner: 10.0,
        control_corner: 10.0,
        control: ControlForm::Block,
        tabs: TabForm::Open,
        page_size: 32.0,
        spacing: 1.05,
        grid_gap: 22.0,
        card_size: 1.1,
        backdrop: BackdropForm::Full,
        backdrop_strength: 0.6,
        player_form: PlayerForm::Floating,
        ..Look::FLOATING
    },
    navigation: Some(TOP_LINE),
    phone: Some(&PHONE),
    ..Style::PLAIN
};

const PHONE: Style = Style {
    key: "poster",
    name: "Cover",
    line: "One cover fills the top",
    preview: &[
        Block(20.0, 0.0, 60.0, 62.0, 0.42),
        Block(30.0, 46.0, 40.0, 6.0, 0.8),
        Block(20.0, 70.0, 18.0, 24.0, 0.24),
        Block(41.0, 70.0, 18.0, 24.0, 0.24),
        Block(62.0, 70.0, 18.0, 24.0, 0.24),
    ],
    look: Look {
        card_corner: 10.0,
        panel_corner: 24.0,
        row_corner: 12.0,
        section_size: 20.0,
        grid_gap: 14.0,
        title_form: TitleForm::Cover,
        player_form: PlayerForm::Floating,
        ..Look::FLOATING
    },
    navigation: Some(THUMB),
    ..Style::PLAIN
};
