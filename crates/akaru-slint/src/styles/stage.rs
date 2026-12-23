use akaru_focus::Row;

use super::{Block, Look, Stops, Style};
use crate::{BackdropForm, EpisodeForm, LiftForm, PlayerForm, SurfaceForm, TabForm, TitleForm};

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
    follows: true,
    order: tools_over_shelves,
    ..Style::PLAIN
};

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

    use super::{super::Shelf, *};
    use crate::focus;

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
                })
                .into(),
            lead: 0,
            lead_first: 0,
        });

        assert_eq!(
            rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            [2, 3, 4].map(focus::row)
        );
    }
}
