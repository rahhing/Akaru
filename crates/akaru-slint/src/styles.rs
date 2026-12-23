use std::{num::NonZeroUsize, rc::Rc};

use akaru_app::HomeSection;
use akaru_focus::{Direction, Focus, Row, RowId};
use slint::{ComponentHandle, Image, Model, ModelExt, ModelRc, VecModel};

use crate::{
    AppWindow, HomeRail, StyleOption, StylePreviewBlock, StyleVoice, Styles, navigation_look::Look,
    pages::Context,
};

macro_rules! styles {
    ($($name:ident),+ $(,)?) => {
        $(mod $name;)+

        pub(crate) const STYLES: &[Style] = &[$($name::STYLE),+];
    };
}

styles![
    floating, poster, cinema, big_type, mosaic, stage, magazine, compact, today,
];

pub(crate) struct Style {
    pub key: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    pub preview: &'static [Block],
    pub follows: bool,
    pub title_form: &'static str,
    pub voice: Voice,
    pub navigation: Option<Look>,
    pub shows_day: bool,
    pub order: fn(Stops) -> Vec<Row>,
    pub arrange: fn(&[HomeRail]) -> Vec<i32>,
    pub step: fn(&[Row], Focus, Direction) -> Move,
    pub prepare: fn(&AppWindow),
    pub connect: fn(&Rc<Context>, &AppWindow),
    pub activate: fn(&AppWindow, Focus) -> bool,
    pub artwork: fn(&AppWindow, &str, &Image),
}

impl Style {
    const PLAIN: Self = Self {
        key: "",
        name: "",
        line: "",
        preview: &[],
        follows: false,
        title_form: "refined",
        voice: Voice::PLAIN,
        navigation: None,
        shows_day: false,
        order: Stops::stacked,
        arrange: |_| Vec::new(),
        step: |_, _, _| Move::Usual,
        prepare: |_| {},
        connect: |_, _| {},
        activate: |_, _| false,
        artwork: |_, _, _| {},
    };
}

pub(crate) struct Voice {
    pub page_size: f32,
    pub page_weight: i32,
    pub section_size: f32,
    pub section_weight: i32,
    pub spacing: f32,
    pub card_size: f32,
}

impl Voice {
    const PLAIN: Self = Self {
        page_size: 30.0,
        page_weight: 700,
        section_size: 22.0,
        section_weight: 600,
        spacing: 1.0,
        card_size: 1.0,
    };
}

pub(crate) struct Block(f32, f32, f32, f32, f32);

#[allow(dead_code)]
pub(crate) struct Stops {
    pub feature: Option<Row>,
    pub tools: Option<Row>,
    pub shelves: Vec<Shelf>,
    pub lead: usize,
    pub lead_first: usize,
    pub lanes: Option<(RowId, NonZeroUsize)>,
    pub day: Option<DayRows>,
}

pub(crate) struct DayRows {
    pub stops: Row,
    pub week: Row,
    pub stacked: bool,
}

#[allow(dead_code)]
pub(crate) struct Shelf {
    pub section: Option<HomeSection>,
    pub row: Row,
    pub state: ShelfState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShelfState {
    Ready,
    Loading,
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum Move {
    Usual,
    Stay,
    To(RowId, usize),
    Enter(RowId, usize),
    Leave,
}

impl Stops {
    pub fn stacked(self) -> Vec<Row> {
        self.feature
            .into_iter()
            .chain(self.tools)
            .chain(self.shelves.into_iter().map(|shelf| shelf.row))
            .collect()
    }
}

pub(crate) fn of(key: &str) -> &'static Style {
    find(STYLES, key)
}

fn find<'a>(styles: &'a [Style], key: &str) -> &'a Style {
    styles
        .iter()
        .find(|style| style.key == key)
        .unwrap_or(&styles[0])
}

pub(crate) fn shown(ui: &AppWindow) -> &'static Style {
    of(&ui.global::<Styles>().get_key())
}

pub(crate) fn apply(ui: &AppWindow, style: &Style) {
    let chosen = ui.global::<Styles>();
    let voice = ui.global::<StyleVoice>();

    voice.set_page_size(style.voice.page_size);
    voice.set_page_weight(style.voice.page_weight);
    voice.set_section_size(style.voice.section_size);
    voice.set_section_weight(style.voice.section_weight);
    voice.set_spacing(style.voice.spacing);
    chosen.set_title_form(style.title_form.into());
    chosen.set_key(style.key.into());
}

pub(crate) fn by_name(name: &str) -> Option<&'static Style> {
    STYLES.iter().find(|style| style.name == name)
}

pub(crate) fn offer(ui: &AppWindow) {
    for style in STYLES {
        (style.prepare)(ui);
    }

    let options = STYLES
        .iter()
        .map(|style| StyleOption {
            key: style.key.into(),
            name: style.name.into(),
            line: style.line.into(),
            preview: ModelRc::new(VecModel::from(
                style
                    .preview
                    .iter()
                    .map(|&Block(x, y, width, height, light)| StylePreviewBlock {
                        x,
                        y,
                        width,
                        height,
                        light,
                    })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect::<Vec<_>>();

    let styles = ui.global::<Styles>();

    styles.set_options(ModelRc::new(VecModel::from(options)));
    styles.on_arrange(|key, rails| {
        rails.model_tracker().track_row_count_changes();

        let shown_rails: Vec<_> = (0..rails.row_count())
            .filter_map(|index| rails.row_data_tracked(index))
            .collect();

        ModelRc::new(VecModel::from((of(&key).arrange)(&shown_rails)))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_style_falls_back_to_the_first() {
        let without_last = &STYLES[..STYLES.len() - 1];
        let removed = STYLES[STYLES.len() - 1].key;

        assert_eq!(find(STYLES, removed).key, removed);
        assert_eq!(find(without_last, removed).key, "floating");
        assert_eq!(of("").key, "floating");
        assert_eq!(of("never-existed").key, "floating");
    }
}
