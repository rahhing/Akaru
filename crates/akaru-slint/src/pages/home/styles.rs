mod big_type;
mod cinema;
mod compact;
mod floating;
mod magazine;
mod mosaic;
mod poster;
mod stage;
mod today;

use akaru_app::{HomeSection, settings::HomeStyle};
use akaru_focus::{Direction, Focus, Row, RowId};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, HomeLook, HomePreviewBlock, HomeStyleOption, HomeStyles};

pub(crate) struct Style {
    pub choice: HomeStyle,
    pub look: HomeLook,
    pub name: &'static str,
    pub line: &'static str,
    pub preview: &'static [Block],
    pub order: fn(Stops) -> Vec<Row>,
    pub step: fn(&[Row], Focus, Direction) -> Move,
}

pub(crate) struct Block(f32, f32, f32, f32, f32);

pub(crate) struct Stops {
    pub feature: Option<Row>,
    pub tools: Option<Row>,
    pub shelves: Vec<Shelf>,
}

pub(crate) struct Shelf {
    pub section: Option<HomeSection>,
    pub row: Row,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum Move {
    Usual,
    Stay,
    To(RowId, usize),
}

pub(crate) const STYLES: [Style; 9] = [
    floating::STYLE,
    poster::STYLE,
    cinema::STYLE,
    big_type::STYLE,
    mosaic::STYLE,
    stage::STYLE,
    magazine::STYLE,
    compact::STYLE,
    today::STYLE,
];

fn stacked(stops: Stops) -> Vec<Row> {
    stops
        .feature
        .into_iter()
        .chain(stops.tools)
        .chain(stops.shelves.into_iter().map(|shelf| shelf.row))
        .collect()
}

fn usual(_: &[Row], _: Focus, _: Direction) -> Move {
    Move::Usual
}

pub(crate) fn of(choice: HomeStyle) -> &'static Style {
    STYLES
        .iter()
        .find(|style| style.choice == choice)
        .unwrap_or(&STYLES[0])
}

pub(crate) fn by_look(look: HomeLook) -> &'static Style {
    STYLES
        .iter()
        .find(|style| style.look == look)
        .unwrap_or(&STYLES[0])
}

pub(crate) fn by_name(name: &str) -> Option<&'static Style> {
    STYLES.iter().find(|style| style.name == name)
}

pub(crate) fn offer(ui: &AppWindow) {
    let options = STYLES
        .iter()
        .map(|style| HomeStyleOption {
            look: style.look,
            name: style.name.into(),
            line: style.line.into(),
            preview: ModelRc::new(VecModel::from(
                style
                    .preview
                    .iter()
                    .map(|&Block(x, y, width, height, light)| HomePreviewBlock {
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

    ui.global::<HomeStyles>()
        .set_options(ModelRc::new(VecModel::from(options)));
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_style_has_its_own_entry() {
        let looks: HashSet<_> = STYLES.iter().map(|style| style.name).collect();

        assert_eq!(looks.len(), STYLES.len());
        assert_eq!(STYLES[0].choice, HomeStyle::default());
        for style in &STYLES {
            assert_eq!(of(style.choice).look, style.look);
            assert_eq!(by_look(style.look).choice, style.choice);
            assert!(!style.line.is_empty() && !style.preview.is_empty());
        }
    }
}
