use akaru_focus::{Flow, Row};

use super::{Block, Stops, Style};

pub(super) const STYLE: Style = Style {
    key: "compact",
    name: "Compact",
    line: "More on the screen, no large picture",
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
    order,
    ..Style::PLAIN
};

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
    use crate::{focus, styles::Shelf};

    fn shelf(row: u64, count: usize) -> Shelf {
        Shelf {
            section: None,
            row: Row::new(RowId(row), Flow::Horizontal, focus::indexed(count)),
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
}
