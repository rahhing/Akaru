use akaru_app::{HomeSection, TodayRow};
use akaru_focus::Row;

use super::{Block, DayRows, Look, Stops, Style};
use crate::{
    ControlForm, EpisodeForm, LiftForm, NavigationEdge, SectionForm, SurfaceForm, TabForm,
    TitleForm, navigation_look,
};

pub(super) const STYLE: Style = Style {
    key: "today",
    name: "Today",
    line: "What is on and where you were",
    preview: &[
        Block(5.0, 10.0, 20.0, 5.0, 0.72),
        Block(5.0, 25.0, 58.0, 1.6, 0.36),
        Block(9.0, 30.0, 9.0, 24.0, 0.2),
        Block(27.0, 30.0, 9.0, 24.0, 0.2),
        Block(38.0, 30.0, 9.0, 24.0, 0.5),
        Block(49.0, 30.0, 9.0, 24.0, 0.5),
        Block(43.0, 21.0, 0.8, 9.0, 0.9),
        Block(67.0, 10.0, 28.0, 44.0, 0.44),
        Block(5.0, 61.0, 11.4, 12.0, 0.16),
        Block(18.1, 61.0, 11.4, 12.0, 0.16),
        Block(31.2, 61.0, 11.4, 12.0, 0.16),
        Block(44.3, 61.0, 11.4, 12.0, 0.16),
        Block(57.4, 61.0, 11.4, 12.0, 0.16),
        Block(70.5, 61.0, 11.4, 12.0, 0.16),
        Block(83.6, 61.0, 11.4, 12.0, 0.16),
        Block(5.0, 80.0, 13.0, 20.0, 0.26),
        Block(20.4, 80.0, 13.0, 20.0, 0.26),
        Block(35.8, 80.0, 13.0, 20.0, 0.26),
        Block(51.2, 80.0, 13.0, 20.0, 0.26),
        Block(66.6, 80.0, 13.0, 20.0, 0.26),
        Block(82.0, 80.0, 13.0, 20.0, 0.26),
    ],
    navigation: Some(navigation_look::Look {
        edge: NavigationEdge::Top,
        stops: navigation_look::in_line,
        menu: navigation_look::others,
    }),
    shows_day: true,
    order,
    look: Look {
        card_corner: 10.0,
        panel_corner: 14.0,
        row_corner: 10.0,
        control_corner: 10.0,
        surface: SurfaceForm::Tile,
        control: ControlForm::Block,
        tabs: TabForm::Line,
        page_size: 26.0,
        section: SectionForm::Small,
        section_size: 18.0,
        spacing: 0.9,
        page_margin: 0.9,
        grid_gap: 16.0,
        row_height: 54.0,
        card_size: 0.95,
        lift: LiftForm::Rise,
        episodes: EpisodeForm::Cards,
        title_form: TitleForm::Cinema,
        ..Look::FLOATING
    },
    phone: Some(&PHONE),
    ..Style::PLAIN
};

const PHONE: Style = Style {
    key: "today",
    name: "Today",
    line: "The day from top to bottom",
    preview: &[
        Block(22.0, 6.0, 26.0, 7.0, 0.76),
        Block(22.0, 22.0, 8.0, 3.0, 0.4),
        Block(34.0, 18.0, 10.0, 15.0, 0.24),
        Block(22.0, 40.0, 56.0, 1.6, 0.9),
        Block(22.0, 52.0, 8.0, 3.0, 0.6),
        Block(34.0, 47.0, 10.0, 15.0, 0.46),
        Block(22.0, 72.0, 8.0, 3.0, 0.6),
        Block(34.0, 67.0, 10.0, 15.0, 0.46),
    ],
    shows_day: true,
    order,
    look: Look {
        card_corner: 9.0,
        panel_corner: 18.0,
        row_corner: 10.0,
        control_corner: 12.0,
        surface: SurfaceForm::Tile,
        control: ControlForm::Block,
        page_size: 32.0,
        section_size: 20.0,
        grid_gap: 14.0,
        row_height: 54.0,
        title_form: TitleForm::Row,
        ..Look::FLOATING
    },
    navigation: Some(navigation_look::THUMB),
    ..Style::PLAIN
};

fn order(stops: Stops) -> Vec<Row> {
    let Some(DayRows {
        stops: day,
        week,
        stacked,
    }) = stops.day
    else {
        return stops
            .tools
            .into_iter()
            .chain(stops.shelves.into_iter().map(|shelf| shelf.row))
            .collect();
    };
    let has_resume = |row: &Row| !row.items.is_empty();

    let mut resume = None;
    let mut shelves = Vec::new();

    for shelf in stops.shelves {
        match shelf.section {
            Some(HomeSection::Today(TodayRow::AiringNext)) => {}
            Some(HomeSection::Today(TodayRow::ContinueWatching)) if has_resume(&shelf.row) => {
                resume = Some(shelf.row);
            }
            _ => shelves.push(shelf.row),
        }
    }

    stops
        .tools
        .into_iter()
        .chain([day])
        .chain(resume.map(|row| if stacked { row } else { row.beside_previous() }))
        .chain(week)
        .chain(shelves)
        .collect()
}

#[cfg(test)]
mod tests {
    use akaru_focus::{Flow, RowId};

    use super::*;
    use crate::{
        focus,
        styles::{Shelf, ShelfState},
    };

    fn row(id: u64, count: usize) -> Row {
        Row::new(RowId(id), Flow::Horizontal, focus::indexed(count))
    }

    fn stops(resumable: usize, day: Option<DayRows>) -> Stops {
        let shelf = |section: Option<TodayRow>, row| Shelf {
            section: section.map(HomeSection::Today),
            row,
            state: ShelfState::Ready,
        };

        Stops {
            feature: Some(row(0, 2)),
            tools: Some(row(9, 1)),
            shelves: vec![
                shelf(Some(TodayRow::RecentlyAdded), row(3, 9)),
                shelf(Some(TodayRow::ContinueWatching), row(1, resumable)),
                shelf(Some(TodayRow::AiringNext), row(41, 9)),
                shelf(None, row(100, 4)),
            ],
            lead: 0,
            lead_first: 0,
            lanes: None,
            day,
        }
    }

    fn day(stacked: bool) -> Option<DayRows> {
        Some(DayRows {
            stops: row(41, 6),
            week: Some(row(42, 7)),
            stacked,
        })
    }

    fn ids(rows: &[Row]) -> Vec<u64> {
        rows.iter().map(|row| row.id.0).collect()
    }

    #[test]
    fn the_day_and_the_resume_card_stand_beside_each_other() {
        let rows = order(stops(5, day(false)));

        assert_eq!(ids(&rows), [9, 41, 1, 42, 3, 100]);
        assert!(rows[2].beside);
    }

    #[test]
    fn a_narrow_window_puts_the_resume_card_below_the_day() {
        let rows = order(stops(5, day(true)));

        assert_eq!(ids(&rows), [9, 41, 1, 42, 3, 100]);
        assert!(!rows[2].beside);
    }

    #[test]
    fn a_day_with_nothing_to_resume_keeps_the_shelf_where_it_was() {
        let rows = order(stops(0, day(false)));

        assert_eq!(ids(&rows), [9, 41, 42, 3, 1, 100]);
    }

    #[test]
    fn a_hidden_schedule_leaves_the_arranged_shelves() {
        let rows = order(stops(5, None));

        assert_eq!(ids(&rows), [9, 3, 1, 41, 100]);
    }
}
