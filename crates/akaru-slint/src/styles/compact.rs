use akaru_focus::{Flow, Row};

use super::{Block, Look, SEMIBOLD, Stops, Style};
use crate::{
    BackdropForm, CaptionForm, ControlForm, EpisodeForm, HeadingForm, LiftForm, NavigationEdge,
    PlayerForm, SectionForm, SurfaceForm, TabForm, TitleForm,
    navigation_look::{self, Links, THUMB},
};

pub(super) const STYLE: Style = Style {
    key: "compact",
    name: "Compact",
    line: "More on the screen",
    preview: &[
        Block(5.0, 8.0, 9.0, 13.0, 0.42),
        Block(15.5, 11.0, 9.0, 2.5, 0.5),
        Block(15.5, 15.5, 6.0, 2.5, 0.24),
        Block(28.0, 8.0, 9.0, 13.0, 0.42),
        Block(38.5, 11.0, 9.0, 2.5, 0.5),
        Block(38.5, 15.5, 6.0, 2.5, 0.24),
        Block(51.0, 8.0, 9.0, 13.0, 0.42),
        Block(61.5, 11.0, 9.0, 2.5, 0.5),
        Block(61.5, 15.5, 6.0, 2.5, 0.24),
        Block(74.0, 8.0, 9.0, 13.0, 0.42),
        Block(84.5, 11.0, 9.0, 2.5, 0.5),
        Block(84.5, 15.5, 6.0, 2.5, 0.24),
        Block(5.0, 25.0, 9.0, 13.0, 0.42),
        Block(15.5, 28.0, 9.0, 2.5, 0.5),
        Block(15.5, 32.5, 6.0, 2.5, 0.24),
        Block(28.0, 25.0, 9.0, 13.0, 0.42),
        Block(38.5, 28.0, 9.0, 2.5, 0.5),
        Block(38.5, 32.5, 6.0, 2.5, 0.24),
        Block(51.0, 25.0, 9.0, 13.0, 0.42),
        Block(61.5, 28.0, 9.0, 2.5, 0.5),
        Block(61.5, 32.5, 6.0, 2.5, 0.24),
        Block(74.0, 25.0, 9.0, 13.0, 0.42),
        Block(84.5, 28.0, 9.0, 2.5, 0.5),
        Block(84.5, 32.5, 6.0, 2.5, 0.24),
        Block(5.0, 48.0, 8.6, 21.0, 0.26),
        Block(15.1, 48.0, 8.6, 21.0, 0.26),
        Block(25.2, 48.0, 8.6, 21.0, 0.26),
        Block(35.3, 48.0, 8.6, 21.0, 0.26),
        Block(45.4, 48.0, 8.6, 21.0, 0.26),
        Block(55.5, 48.0, 8.6, 21.0, 0.26),
        Block(65.6, 48.0, 8.6, 21.0, 0.26),
        Block(75.7, 48.0, 8.6, 21.0, 0.26),
        Block(85.8, 48.0, 8.6, 21.0, 0.26),
        Block(5.0, 74.0, 8.6, 21.0, 0.26),
        Block(15.1, 74.0, 8.6, 21.0, 0.26),
        Block(25.2, 74.0, 8.6, 21.0, 0.26),
        Block(35.3, 74.0, 8.6, 21.0, 0.26),
        Block(45.4, 74.0, 8.6, 21.0, 0.26),
        Block(55.5, 74.0, 8.6, 21.0, 0.26),
        Block(65.6, 74.0, 8.6, 21.0, 0.26),
        Block(75.7, 74.0, 8.6, 21.0, 0.26),
        Block(85.8, 74.0, 8.6, 21.0, 0.26),
    ],
    navigation: Some(navigation_look::Look {
        edge: NavigationEdge::Left,
        stops: side_stops,
        menu: navigation_look::others,
    }),
    order,
    look: Look {
        card_corner: 6.0,
        panel_corner: 10.0,
        row_corner: 6.0,
        control_corner: 8.0,
        surface: SurfaceForm::Line,
        control: ControlForm::Block,
        tabs: TabForm::Line,
        heading: HeadingForm::Dense,
        page_size: 18.0,
        page_weight: SEMIBOLD,
        section: SectionForm::Small,
        section_size: 14.0,
        spacing: 0.65,
        page_margin: 0.55,
        grid_gap: 12.0,
        row_height: 38.0,
        card_size: 0.72,
        caption: CaptionForm::Tight,
        lift: LiftForm::Ring,
        episodes: EpisodeForm::Table,
        backdrop: BackdropForm::None,
        backdrop_strength: 0.0,
        player_form: PlayerForm::Floating,
        ..Look::FLOATING
    },
    phone: Some(&PHONE),
    ..Style::PLAIN
};

const PHONE: Style = Style {
    key: "compact",
    name: "List",
    line: "Everything, line by line",
    preview: &[
        Block(22.0, 8.0, 16.0, 14.0, 0.42),
        Block(42.0, 10.0, 28.0, 3.0, 0.6),
        Block(42.0, 16.0, 18.0, 3.0, 0.3),
        Block(22.0, 30.0, 16.0, 14.0, 0.42),
        Block(42.0, 32.0, 28.0, 3.0, 0.6),
        Block(42.0, 38.0, 18.0, 3.0, 0.3),
        Block(22.0, 52.0, 16.0, 14.0, 0.42),
        Block(42.0, 54.0, 28.0, 3.0, 0.6),
        Block(42.0, 60.0, 18.0, 3.0, 0.3),
        Block(22.0, 74.0, 16.0, 14.0, 0.42),
        Block(42.0, 76.0, 28.0, 3.0, 0.6),
        Block(42.0, 82.0, 18.0, 3.0, 0.3),
    ],
    look: Look {
        card_corner: 7.0,
        panel_corner: 14.0,
        row_corner: 7.0,
        control_corner: 12.0,
        surface: SurfaceForm::Line,
        control: ControlForm::Block,
        heading: HeadingForm::Masthead,
        page_size: 28.0,
        section_size: 19.0,
        grid_gap: 12.0,
        row_height: 52.0,
        card_size: 0.86,
        lift: LiftForm::Ring,
        episodes: EpisodeForm::Columns,
        backdrop: BackdropForm::None,
        backdrop_strength: 0.0,
        title_form: TitleForm::Row,
        player_form: PlayerForm::Floating,
        ..Look::FLOATING
    },
    navigation: Some(THUMB),
    ..Style::PLAIN
};

fn side_stops(links: &Links) -> Vec<i32> {
    let (search, tools) = links.tools.split_at(links.tools.len().min(1));

    let rest = if links.tall_bar.is_empty() {
        std::slice::from_ref(&links.more)
    } else {
        &links.others
    };

    [search, &links.places, rest, tools, &[links.profile]].concat()
}

fn order(stops: Stops) -> Vec<Row> {
    let lanes = stops.lanes;

    let shelves = stops.shelves.into_iter().map(|shelf| match lanes {
        Some((row, lanes)) if row == shelf.row.id => Row {
            flow: Flow::Lanes { lanes },
            ..shelf.row
        },
        _ => shelf.row,
    });

    stops.tools.into_iter().chain(shelves).collect()
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use akaru_focus::RowId;

    use super::*;
    use crate::{
        focus,
        styles::{Shelf, ShelfState},
    };

    fn shelf(row: u64, count: usize) -> Shelf {
        Shelf {
            section: None,
            row: Row::new(RowId(row), Flow::Horizontal, focus::indexed(count)),
            state: ShelfState::Ready,
        }
    }

    #[test]
    fn only_the_first_shelf_takes_two_lines_and_the_feature_is_left_out() {
        let two = NonZeroUsize::new(2).unwrap();
        let rows = order(Stops {
            feature: Some(shelf(0, 2).row),
            tools: Some(shelf(9, 1).row),
            shelves: vec![shelf(1, 12), shelf(2, 20)],
            lead: 0,
            lead_first: 0,
            lanes: Some((RowId(1), two)),
            day: None,
        });

        assert_eq!(
            rows.iter().map(|row| row.id.0).collect::<Vec<_>>(),
            [9, 1, 2]
        );
        assert_eq!(rows[1].flow, Flow::Lanes { lanes: two });
        assert_eq!(rows[2].flow, Flow::Horizontal);
    }

    #[test]
    fn the_side_bar_walks_from_search_to_the_profile() {
        let mut links = Links {
            places: vec![0, 1],
            others: vec![35, 8],
            tools: vec![7, 21, 22],
            tall_bar: Vec::new(),
            more: 37,
            profile: 38,
        };

        assert_eq!(side_stops(&links), [7, 0, 1, 37, 21, 22, 38]);

        links.tall_bar = vec![0];

        assert_eq!(side_stops(&links), [7, 0, 1, 35, 8, 21, 22, 38]);
    }
}
