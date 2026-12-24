use slint::{Model, ModelRc, SharedString, VecModel};

use crate::{HomeRail, Poster, diff_model::sync_rows, styles::ShelfState};

pub(super) struct Shelf {
    pub title: SharedString,
    pub cards: Vec<Poster>,
    pub state: ShelfState,
}

impl Shelf {
    pub fn ready(title: SharedString, cards: Vec<Poster>) -> Self {
        Self {
            title,
            cards,
            state: ShelfState::Ready,
        }
    }

    fn continues(&self, shown: &HomeRail) -> bool {
        let opens_alike = |card: Poster| {
            self.cards
                .first()
                .is_some_and(|first| first.title == card.title)
        };

        self.title == shown.title && shown.posters.row_data(0).is_none_or(opens_alike)
    }

    fn cards_in(&self, shown: ModelRc<Poster>) -> ModelRc<Poster> {
        let Some(cards) = shown.as_any().downcast_ref::<VecModel<Poster>>() else {
            return ModelRc::new(VecModel::from(self.cards.clone()));
        };

        sync_rows(cards, &self.cards);

        shown
    }

    fn rail(&self, index: usize, posters: ModelRc<Poster>) -> HomeRail {
        HomeRail {
            row: index as i32 + 1,
            loading: self.state == ShelfState::Loading,
            failed: self.state == ShelfState::Retry,
            empty: match self.state {
                ShelfState::Retry => "This list couldn’t be loaded",
                ShelfState::Ready | ShelfState::Loading => "No novels in this genre yet",
            }
            .into(),
            title: self.title.clone(),
            posters,
            ..Default::default()
        }
    }

    fn new_rail(&self, index: usize) -> HomeRail {
        self.rail(index, self.cards_in(ModelRc::default()))
    }
}

pub(super) fn refresh(
    shown: ModelRc<HomeRail>,
    next: Vec<Shelf>,
    show: impl FnOnce(ModelRc<HomeRail>),
) {
    let model = refreshed(shown.clone(), next);

    if model != shown {
        show(model);
    }
}

fn refreshed(shown: ModelRc<HomeRail>, next: Vec<Shelf>) -> ModelRc<HomeRail> {
    let Some(rows) = shown.as_any().downcast_ref::<VecModel<HomeRail>>() else {
        return ModelRc::new(VecModel::from(
            next.iter()
                .enumerate()
                .map(|(index, shelf)| shelf.new_rail(index))
                .collect::<Vec<_>>(),
        ));
    };

    for (index, shelf) in next.iter().enumerate() {
        let kept = (index..rows.row_count()).find_map(|row| {
            Some((
                row,
                rows.row_data(row).filter(|rail| shelf.continues(rail))?,
            ))
        });

        let Some((row, before)) = kept else {
            rows.insert(index, shelf.new_rail(index));
            continue;
        };
        let rail = shelf.rail(index, shelf.cards_in(before.posters.clone()));

        for _ in index..row {
            rows.remove(index);
        }
        if rail != before {
            rows.set_row_data(index, rail);
        }
    }
    while rows.row_count() > next.len() {
        rows.remove(rows.row_count() - 1);
    }

    shown
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use slint::ModelExt;

    use super::*;

    fn shelf(title: &str, cards: &[&str]) -> Shelf {
        Shelf::ready(
            title.into(),
            cards
                .iter()
                .map(|card| Poster {
                    title: (*card).into(),
                    ..Default::default()
                })
                .collect(),
        )
    }

    fn unready(title: &str, state: ShelfState) -> Shelf {
        Shelf {
            state,
            ..shelf(title, &[])
        }
    }

    fn posters(shelves: &ModelRc<HomeRail>, index: usize) -> ModelRc<Poster> {
        shelves.row_data(index).unwrap().posters
    }

    fn names(shelves: &ModelRc<HomeRail>) -> Vec<(String, usize)> {
        shelves
            .iter()
            .map(|shelf| (shelf.title.to_string(), shelf.posters.row_count()))
            .collect()
    }

    #[test]
    fn a_refresh_keeps_the_shelves_that_are_still_there() {
        let shown = refreshed(
            ModelRc::default(),
            vec![shelf("Reading", &["A", "B"]), shelf("Trending", &["C"])],
        );
        let reading = posters(&shown, 0);
        let trending = posters(&shown, 1);

        let again = refreshed(
            shown.clone(),
            vec![
                shelf("Reading", &["A", "B", "D"]),
                shelf("Local", &["E"]),
                shelf("Trending", &["C"]),
            ],
        );

        assert!(again == shown);
        assert!(posters(&again, 0) == reading);
        assert!(posters(&again, 2) == trending);
        assert_eq!(
            again.iter().map(|shelf| shelf.row).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(
            names(&again),
            [
                ("Reading".into(), 3),
                ("Local".into(), 1),
                ("Trending".into(), 1)
            ]
        );

        let fewer = refreshed(again, vec![shelf("Trending", &["C"])]);

        assert!(posters(&fewer, 0) == trending);
        assert_eq!(names(&fewer), [("Trending".into(), 1)]);
    }

    #[test]
    fn a_list_that_arrives_changes_its_own_row_and_no_other() {
        let waiting = |title| unready(title, ShelfState::Loading);
        let shown = refreshed(
            ModelRc::default(),
            vec![waiting("Trending"), waiting("Popular"), waiting("New")],
        );
        let popular = posters(&shown, 1);

        let changed = Rc::new(RefCell::new(Vec::new()));
        let log = changed.clone();
        let _watched = shown.clone().filter(move |rail| {
            log.borrow_mut().push(rail.title.to_string());
            true
        });

        changed.take();

        let arrived = refreshed(
            shown.clone(),
            vec![
                waiting("Trending"),
                shelf("Popular", &["A", "B"]),
                waiting("New"),
            ],
        );

        assert!(arrived == shown);
        assert!(posters(&arrived, 1) == popular);
        assert_eq!(popular.row_count(), 2);
        assert_eq!(changed.take(), ["Popular"]);

        refreshed(
            arrived,
            vec![
                waiting("Trending"),
                shelf("Popular", &["A", "B"]),
                unready("New", ShelfState::Retry),
            ],
        );

        assert_eq!(changed.take(), ["New"]);
        assert!(shown.row_data(2).unwrap().failed);
    }

    #[test]
    fn other_results_under_the_same_title_are_a_new_shelf() {
        let shown = refreshed(ModelRc::default(), vec![shelf("Results", &["A", "B"])]);
        let before = posters(&shown, 0);

        let searched = refreshed(shown, vec![shelf("Results", &["C"])]);

        assert!(posters(&searched, 0) != before);
        assert_eq!(names(&searched), [("Results".into(), 1)]);
    }

    #[test]
    fn a_refresh_hands_the_page_no_second_model() {
        let shown = refreshed(ModelRc::default(), vec![shelf("Reading", &["A"])]);
        let mut handed = 0;

        refresh(shown.clone(), vec![shelf("Reading", &["A"])], |_| {
            handed += 1
        });
        refresh(shown, vec![shelf("Reading", &["A", "B"])], |_| handed += 1);

        assert_eq!(handed, 0);

        refresh(ModelRc::default(), vec![shelf("Reading", &["A"])], |_| {
            handed += 1
        });

        assert_eq!(handed, 1);
    }
}
