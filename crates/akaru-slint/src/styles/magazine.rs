use std::num::NonZeroUsize;

use akaru_app::{HomeSection, TodayRow};
use akaru_focus::{Flow, Row};
use slint::{Model, ModelRc};

use super::{BOLD, Block, Look, Shelf, ShelfState, Stops, Style};
use crate::{
    BackdropForm, ControlForm, EpisodeForm, HeadingForm, HomeRail, LiftForm, NavigationEdge,
    PlayerForm, SectionForm, SurfaceForm, TabForm, TitleForm,
    navigation_look::{self, Links, others},
};

pub(super) const STYLE: Style = Style {
    key: "magazine",
    name: "Magazine",
    line: "Like opening a good magazine",
    preview: &[
        Block(5.0, 10.0, 40.0, 9.0, 0.9),
        Block(5.0, 25.0, 20.0, 3.0, 0.4),
        Block(5.0, 31.0, 17.0, 3.0, 0.4),
        Block(36.0, 6.0, 59.0, 42.0, 0.26),
        Block(5.0, 56.0, 52.0, 20.0, 0.32),
        Block(60.0, 56.0, 35.0, 20.0, 0.22),
        Block(5.0, 84.0, 27.0, 5.0, 0.2),
        Block(36.5, 84.0, 27.0, 5.0, 0.2),
        Block(68.0, 84.0, 27.0, 5.0, 0.2),
    ],
    navigation: Some(navigation_look::Look {
        edge: NavigationEdge::Top,
        stops: along_the_line,
        menu: others,
    }),
    order,
    arrange: |rails| {
        arrange(rails.iter().map(Contents::of_rail))
            .into_iter()
            .map(|spread| spread as i32)
            .collect()
    },
    look: Look {
        card_corner: 3.0,
        panel_corner: 4.0,
        row_corner: 4.0,
        control_corner: 4.0,
        surface: SurfaceForm::Line,
        control: ControlForm::Block,
        tabs: TabForm::Line,
        heading: HeadingForm::Masthead,
        section: SectionForm::Ruled,
        section_size: 28.0,
        section_weight: BOLD,
        spacing: 1.3,
        page_margin: 1.35,
        grid_gap: 28.0,
        row_height: 68.0,
        card_size: 1.1,
        lift: LiftForm::Ring,
        episodes: EpisodeForm::Numbered,
        backdrop: BackdropForm::Plate,
        backdrop_strength: 0.0,
        title_form: TitleForm::Type,
        player_form: PlayerForm::Type,
        ..Look::FLOATING
    },
    ..Style::PLAIN
};

const EPISODES: i32 = 1;
const LIST_ROWS: NonZeroUsize = NonZeroUsize::new(3).unwrap();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spread {
    Plain,
    Lead,
    Pair,
    List,
    Strip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Episodes,
    Posters,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Contents {
    kind: Kind,
    items: usize,
    loading: bool,
}

impl Contents {
    fn suited(self) -> &'static [Spread] {
        match (self.kind, self.items) {
            (Kind::Posters, 0) if self.loading => &[Spread::List, Spread::Lead, Spread::Strip],
            (_, 0) => &[],
            (Kind::Episodes, 1) => &[Spread::Pair, Spread::Lead],
            (Kind::Episodes, _) => &[Spread::Pair, Spread::Strip, Spread::Lead],
            (Kind::Posters, 1..=3) => &[Spread::Lead, Spread::Strip],
            (Kind::Posters, _) => &[Spread::List, Spread::Lead, Spread::Strip],
        }
    }

    fn of_rail(rail: &HomeRail) -> Self {
        let (kind, items) = if rail.kind == EPISODES {
            (Kind::Episodes, counted(&rail.episodes))
        } else {
            (Kind::Posters, counted(&rail.posters))
        };

        Self {
            kind,
            items,
            loading: rail.loading,
        }
    }

    fn of_shelf(shelf: &Shelf) -> Self {
        let kind = match shelf.section {
            Some(
                HomeSection::AiredRecently
                | HomeSection::Today(TodayRow::ContinueWatching | TodayRow::NextUp),
            ) => Kind::Episodes,
            _ => Kind::Posters,
        };

        let items = match shelf.state {
            ShelfState::Retry => 0,
            _ => shelf.row.items.len(),
        };

        Self {
            kind,
            items,
            loading: shelf.state == ShelfState::Loading,
        }
    }
}

fn along_the_line(links: &Links) -> Vec<i32> {
    let (search, signs) = links.tools.split_at(links.tools.len().min(1));

    search
        .iter()
        .chain(&links.places)
        .chain([&links.more])
        .chain(signs)
        .chain([&links.profile])
        .copied()
        .collect()
}

fn counted<T: 'static>(rows: &ModelRc<T>) -> usize {
    rows.model_tracker().track_row_count_changes();

    rows.row_count()
}

fn arrange(sections: impl IntoIterator<Item = Contents>) -> Vec<Spread> {
    let mut used = vec![Spread::Lead];

    sections
        .into_iter()
        .map(|contents| {
            let longest_unseen = contents
                .suited()
                .iter()
                .copied()
                .min_by_key(|spread| used.iter().rposition(|earlier| earlier == spread));

            used.extend(longest_unseen);
            longest_unseen.unwrap_or(Spread::Plain)
        })
        .collect()
}

fn order(stops: Stops) -> Vec<Row> {
    let spreads = arrange(stops.shelves.iter().map(Contents::of_shelf));
    let shelves = stops
        .shelves
        .into_iter()
        .zip(spreads)
        .map(|(shelf, spread)| match spread {
            Spread::List => Row {
                flow: Flow::Lanes { lanes: LIST_ROWS },
                ..shelf.row
            },
            _ => shelf.row,
        });

    stops
        .feature
        .into_iter()
        .chain(stops.tools)
        .chain(shelves)
        .collect()
}

#[cfg(test)]
mod tests {
    use akaru_focus::{Item, ItemKey, RowId};

    use super::*;

    const COUNTS: [usize; 7] = [0, 1, 2, 3, 4, 9, 40];

    fn ready(kind: Kind, items: usize) -> Contents {
        Contents {
            kind,
            items,
            loading: false,
        }
    }

    #[test]
    fn a_usual_home_moves_through_every_spread() {
        let spreads = arrange([
            ready(Kind::Episodes, 9),
            ready(Kind::Posters, 12),
            ready(Kind::Episodes, 6),
            ready(Kind::Posters, 20),
            ready(Kind::Posters, 20),
            ready(Kind::Posters, 20),
        ]);

        assert_eq!(
            spreads,
            [
                Spread::Pair,
                Spread::List,
                Spread::Strip,
                Spread::Lead,
                Spread::List,
                Spread::Strip,
            ]
        );
    }

    #[test]
    fn no_spread_follows_itself_even_across_empty_sections() {
        let options: Vec<Contents> = [Kind::Episodes, Kind::Posters]
            .into_iter()
            .flat_map(|kind| COUNTS.map(|items| ready(kind, items)))
            .chain([Contents {
                loading: true,
                ..ready(Kind::Posters, 0)
            }])
            .collect();

        for first in &options {
            for second in &options {
                for third in &options {
                    for fourth in &options {
                        let spreads = arrange([*first, *second, *third, *fourth]);
                        let shown: Vec<_> = std::iter::once(Spread::Lead)
                            .chain(spreads)
                            .filter(|spread| *spread != Spread::Plain)
                            .collect();

                        assert!(shown.windows(2).all(|pair| pair[0] != pair[1]));
                    }
                }
            }
        }
    }

    #[test]
    fn short_sections_never_become_a_numbered_list() {
        for items in 1..=3 {
            for spread in arrange([ready(Kind::Posters, items); 6]) {
                assert_ne!(spread, Spread::List);
            }
        }
    }

    #[test]
    fn an_empty_section_stays_plain_and_leaves_the_rhythm_alone() {
        let with = arrange([
            ready(Kind::Posters, 9),
            ready(Kind::Posters, 0),
            ready(Kind::Posters, 9),
        ]);
        let without = arrange([ready(Kind::Posters, 9), ready(Kind::Posters, 9)]);

        assert_eq!(with[1], Spread::Plain);
        assert_eq!([with[0], with[2]], without[..]);
    }

    #[test]
    fn a_section_keeps_its_spread_when_its_titles_arrive() {
        let loading = Contents {
            loading: true,
            ..ready(Kind::Posters, 0)
        };
        let before = arrange([ready(Kind::Episodes, 5), loading, ready(Kind::Posters, 9)]);
        let after = arrange([
            ready(Kind::Episodes, 5),
            ready(Kind::Posters, 20),
            ready(Kind::Posters, 9),
        ]);

        assert_eq!(before, after);
    }

    #[test]
    fn keys_walk_the_masthead_from_the_search_to_the_profile() {
        let links = Links {
            places: vec![0, 1],
            others: vec![35, 8],
            tools: vec![7, 21, 22],
            tall_bar: Vec::new(),
            more: 37,
            profile: 38,
        };

        assert_eq!(along_the_line(&links), [7, 0, 1, 37, 21, 22, 38]);
    }

    #[test]
    fn numbered_lists_are_read_down_their_columns() {
        let row = |id, count| {
            Row::new(
                RowId(id),
                Flow::Horizontal,
                (0..count).map(|key| Item::new(ItemKey(key))),
            )
        };
        let shelf = |section, id, count| Shelf {
            section,
            row: row(id, count),
            state: ShelfState::Ready,
        };

        let rows = order(Stops {
            feature: Some(row(0, 2)),
            tools: Some(row(60_000, 1)),
            shelves: vec![
                shelf(Some(HomeSection::Today(TodayRow::ContinueWatching)), 1, 6),
                shelf(Some(HomeSection::Trending), 2, 9),
            ],
            lead: 0,
            lead_first: 0,
            lanes: None,
            day: None,
        });

        assert_eq!(
            rows.iter().map(|row| row.id.0).collect::<Vec<_>>(),
            [0, 60_000, 1, 2]
        );
        assert_eq!(rows[2].flow, Flow::Horizontal);
        assert_eq!(rows[3].flow, Flow::Lanes { lanes: LIST_ROWS });
    }
}
