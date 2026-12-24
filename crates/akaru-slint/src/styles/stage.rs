use akaru_focus::{Focus, Row};
use slint::{ComponentHandle, Model};

use super::{Block, Look, Stops, Style};
use crate::{
    AppWindow, BackdropForm, EpisodeForm, HomeData, LiftForm, NavigationEdge, PlayerForm,
    SurfaceForm, TabForm, TitleForm, focus,
    navigation_look::{self, Links},
};

pub(super) const STYLE: Style = Style {
    key: "stage",
    name: "Stage",
    line: "One row in the middle",
    preview: &[
        Block(0.0, 0.0, 100.0, 100.0, 0.07),
        Block(7.0, 24.0, 18.0, 4.0, 0.5),
        Block(7.0, 32.0, 40.0, 40.0, 0.52),
        Block(49.0, 32.0, 15.0, 40.0, 0.24),
        Block(66.0, 32.0, 15.0, 40.0, 0.24),
        Block(83.0, 32.0, 17.0, 40.0, 0.24),
        Block(7.0, 86.0, 15.0, 14.0, 0.12),
        Block(24.0, 86.0, 15.0, 14.0, 0.12),
        Block(41.0, 86.0, 15.0, 14.0, 0.12),
        Block(58.0, 86.0, 15.0, 14.0, 0.12),
        Block(75.0, 86.0, 15.0, 14.0, 0.12),
    ],
    look: Look {
        card_corner: 16.0,
        row_corner: 14.0,
        surface: SurfaceForm::Bare,
        tabs: TabForm::Open,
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
    follows: true,
    navigation: Some(navigation_look::Look {
        edge: NavigationEdge::Left,
        stops: down_the_column,
        menu: navigation_look::others,
    }),
    order: tools_over_shelves,
    activate: play_from_the_card,
    ..Style::PLAIN
};

fn down_the_column(links: &Links) -> Vec<i32> {
    let (search, tools) = links.tools.split_at(links.tools.len().min(1));

    search
        .iter()
        .chain(&links.places)
        .chain([&links.more])
        .chain(tools)
        .chain([&links.profile])
        .copied()
        .collect()
}

fn play_from_the_card(ui: &AppWindow, focus: Focus) -> bool {
    let home = ui.global::<HomeData>();

    let poster = home
        .get_rails()
        .iter()
        .find(|rail| focus::row(rail.row) == focus.row)
        .and_then(|rail| rail.posters.row_data(focus::item_index(focus)));
    let plays = poster.is_some_and(|poster| home.invoke_plays(poster));

    if plays {
        home.invoke_play();
    }

    plays
}

fn tools_over_shelves(stops: Stops) -> Vec<Row> {
    stops
        .tools
        .into_iter()
        .chain(stops.shelves.into_iter().map(|shelf| shelf.row))
        .collect()
}

#[cfg(test)]
mod tests {
    use akaru_focus::Flow;

    use super::{
        super::{Shelf, ShelfState},
        *,
    };

    fn row(id: i32, count: usize) -> Row {
        Row::new(focus::row(id), Flow::Horizontal, focus::indexed(count))
    }

    #[test]
    fn the_shelves_follow_the_tools_and_the_feature_has_no_stop() {
        let rows = tools_over_shelves(Stops {
            feature: Some(row(1, 2)),
            tools: Some(row(2, 1)),
            shelves: [3, 4]
                .map(|id| Shelf {
                    section: None,
                    row: row(id, 5),
                    state: ShelfState::Ready,
                })
                .into(),
            lead: 0,
            lead_first: 0,
            lanes: None,
            day: None,
        });

        assert_eq!(
            rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            [2, 3, 4].map(focus::row)
        );
    }

    #[test]
    fn the_column_is_walked_from_top_to_bottom_as_it_is_drawn() {
        let links = Links {
            places: vec![0, 1],
            others: vec![35, 8],
            tools: vec![7, 21, 22],
            tall_bar: Vec::new(),
            more: 37,
            profile: 38,
        };

        assert_eq!(down_the_column(&links), [7, 0, 1, 37, 21, 22, 38]);
    }
}
