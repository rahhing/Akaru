use akaru_app::{HomeSection, TodayRow};
use akaru_focus::{Flow, Item, Row};

use super::{BOLD, Block, Look, Stops, Style};
use crate::{
    BackdropForm, ControlForm, EpisodeForm, HeadingForm, LiftForm, NavigationEdge, PlayerForm,
    SectionForm, SurfaceForm, TabForm, TitleForm, focus, navigation_look,
};

pub(super) const STYLE: Style = Style {
    key: "big-type",
    name: "Big type",
    line: "Titles as huge words",
    preview: &[
        Block(6.0, 12.0, 62.0, 14.0, 0.76),
        Block(6.0, 33.0, 48.0, 14.0, 0.26),
        Block(6.0, 54.0, 70.0, 14.0, 0.26),
        Block(6.0, 75.0, 40.0, 14.0, 0.26),
    ],
    navigation: Some(navigation_look::Look {
        edge: NavigationEdge::Top,
        stops: navigation_look::in_line,
        menu: navigation_look::everything_else,
    }),
    follows: true,
    words: true,
    order: words_first,
    look: Look {
        card_corner: 4.0,
        panel_corner: 8.0,
        row_corner: 4.0,
        control_corner: 4.0,
        surface: SurfaceForm::Line,
        control: ControlForm::Plain,
        tabs: TabForm::Open,
        heading: HeadingForm::Giant,
        page_size: 88.0,
        page_tracking: -0.035,
        section: SectionForm::Large,
        section_size: 40.0,
        section_weight: BOLD,
        spacing: 1.2,
        page_margin: 1.1,
        grid_gap: 24.0,
        row_height: 72.0,
        lift: LiftForm::Ring,
        episodes: EpisodeForm::Numbered,
        backdrop: BackdropForm::Full,
        backdrop_strength: 0.45,
        title_form: TitleForm::Type,
        player_form: PlayerForm::Type,
        ..Look::FLOATING
    },
    phone: Some(&PHONE),
    ..Style::PLAIN
};

const PHONE: Style = Style {
    key: "big-type",
    name: "Big type",
    line: "Titles as huge words",
    preview: &[
        Block(22.0, 8.0, 50.0, 13.0, 0.8),
        Block(22.0, 26.0, 16.0, 7.0, 0.5),
        Block(22.0, 42.0, 40.0, 13.0, 0.26),
        Block(22.0, 60.0, 54.0, 13.0, 0.26),
        Block(22.0, 78.0, 34.0, 13.0, 0.26),
    ],
    follows: true,
    words: true,
    order: words_first,
    look: Look {
        card_corner: 5.0,
        panel_corner: 10.0,
        row_corner: 5.0,
        control_corner: 8.0,
        surface: SurfaceForm::Line,
        control: ControlForm::Plain,
        heading: HeadingForm::Plain,
        page_size: 52.0,
        page_weight: 800,
        page_tracking: -0.045,
        section: SectionForm::Large,
        section_size: 28.0,
        section_weight: BOLD,
        grid_gap: 14.0,
        row_height: 60.0,
        lift: LiftForm::Ring,
        backdrop: BackdropForm::Full,
        backdrop_strength: 0.45,
        title_form: TitleForm::Word,
        player_form: PlayerForm::Type,
        ..Look::FLOATING
    },
    navigation: Some(navigation_look::THUMB),
    ..Style::PLAIN
};

fn words_first(mut stops: Stops) -> Vec<Row> {
    let continuing = stops.shelves.iter().position(|shelf| {
        shelf.section == Some(HomeSection::Today(TodayRow::ContinueWatching))
            && !shelf.row.items.is_empty()
    });
    let Some(position) = continuing else {
        return tools_first(stops);
    };

    let row = stops.shelves.remove(position).row;
    let words = Row {
        flow: Flow::Vertical,
        items: words(row.items.len(), stops.lead_first, stops.lead),
        ..row
    };

    stops.feature = None;

    stops
        .tools
        .take()
        .into_iter()
        .chain([words])
        .chain(stops.stacked())
        .collect()
}

fn tools_first(mut stops: Stops) -> Vec<Row> {
    stops
        .tools
        .take()
        .into_iter()
        .chain(stops.stacked())
        .collect()
}

fn words(total: usize, first: usize, shown: usize) -> Vec<Item> {
    let shown = shown.max(1);
    let end = (first + shown).min(total);
    let turns_pages = first > 0 || end < total;

    (first..end)
        .chain(turns_pages.then_some(total))
        .map(|index| Item::new(focus::key(index)))
        .collect()
}

#[cfg(test)]
mod tests {
    use akaru_focus::RowId;

    use super::{
        super::{Shelf, ShelfState},
        *,
    };

    const FEATURE: RowId = RowId(0);
    const WORDS: RowId = RowId(1);
    const MOVIES: RowId = RowId(5);
    const TOOLS: RowId = RowId(9);

    fn row(id: RowId, count: usize) -> Row {
        Row::new(id, Flow::Horizontal, focus::indexed(count))
    }

    fn stops(continuing: usize, lead_first: usize, lead: usize) -> Stops {
        Stops {
            feature: Some(row(FEATURE, 2)),
            tools: Some(row(TOOLS, 1)),
            shelves: vec![
                Shelf {
                    section: Some(HomeSection::Movies),
                    row: row(MOVIES, 4),
                    state: ShelfState::Ready,
                },
                Shelf {
                    section: Some(HomeSection::Today(TodayRow::ContinueWatching)),
                    row: row(WORDS, continuing),
                    state: ShelfState::Ready,
                },
            ],
            lead,
            lead_first,
            lanes: None,
            day: None,
        }
    }

    fn keys(row: &Row) -> Vec<u64> {
        row.items.iter().map(|item| item.key.0).collect()
    }

    fn ids(rows: &[Row]) -> Vec<RowId> {
        rows.iter().map(|row| row.id).collect()
    }

    #[test]
    fn the_words_come_first_and_run_downwards() {
        let rows = words_first(stops(9, 4, 4));

        assert_eq!(ids(&rows), [TOOLS, WORDS, MOVIES]);
        assert_eq!(rows[1].flow, Flow::Vertical);
        assert_eq!(keys(&rows[1]), [4, 5, 6, 7, 9]);
    }

    #[test]
    fn a_short_page_and_a_single_title_stay_inside_the_list() {
        assert_eq!(keys(&words_first(stops(9, 8, 1))[1]), [8, 9]);
        assert_eq!(keys(&words_first(stops(1, 0, 0))[1]), [0]);
        assert_eq!(keys(&words_first(stops(3, 0, 3))[1]), [0, 1, 2]);
    }

    #[test]
    fn with_nothing_to_continue_the_feature_leads() {
        let rows = words_first(stops(0, 0, 0));

        assert_eq!(ids(&rows), [TOOLS, FEATURE, MOVIES, WORDS]);
    }
}
