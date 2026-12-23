use slint::{Model, ModelRc, SharedString, VecModel};

use crate::{MangaShelf, Poster, diff_model::sync_rows};

pub(super) struct Shelf {
    pub title: SharedString,
    pub cards: Vec<Poster>,
}

impl Shelf {
    fn continues(&self, shown: &MangaShelf) -> bool {
        self.title == shown.title
            && self.cards.first().map(|card| &card.title)
                == shown.entries.row_data(0).map(|card| card.title).as_ref()
    }

    fn update(&self, shown: &MangaShelf) -> bool {
        let Some(entries) = shown.entries.as_any().downcast_ref::<VecModel<Poster>>() else {
            return false;
        };

        sync_rows(entries, &self.cards);

        true
    }
}

impl From<Shelf> for MangaShelf {
    fn from(shelf: Shelf) -> Self {
        Self {
            title: shelf.title,
            entries: ModelRc::new(VecModel::from(shelf.cards)),
        }
    }
}

pub(super) fn refresh(
    shown: ModelRc<MangaShelf>,
    next: Vec<Shelf>,
    show: impl FnOnce(ModelRc<MangaShelf>),
) {
    let model = refreshed(shown.clone(), next);

    if model != shown {
        show(model);
    }
}

fn refreshed(shown: ModelRc<MangaShelf>, next: Vec<Shelf>) -> ModelRc<MangaShelf> {
    let Some(rows) = shown.as_any().downcast_ref::<VecModel<MangaShelf>>() else {
        return ModelRc::new(VecModel::from(
            next.into_iter().map(MangaShelf::from).collect::<Vec<_>>(),
        ));
    };
    let wanted = next.len();

    for (index, shelf) in next.into_iter().enumerate() {
        let kept = (index..rows.row_count()).find(|row| {
            rows.row_data(*row)
                .is_some_and(|shown| shelf.continues(&shown) && shelf.update(&shown))
        });

        match kept {
            Some(row) => {
                for _ in index..row {
                    rows.remove(index);
                }
            }
            None => rows.insert(index, shelf.into()),
        }
    }
    while rows.row_count() > wanted {
        rows.remove(rows.row_count() - 1);
    }

    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(title: &str, cards: &[&str]) -> Shelf {
        Shelf {
            title: title.into(),
            cards: cards
                .iter()
                .map(|card| Poster {
                    title: (*card).into(),
                    ..Default::default()
                })
                .collect(),
        }
    }

    fn entries(shelves: &ModelRc<MangaShelf>, index: usize) -> ModelRc<Poster> {
        shelves.row_data(index).unwrap().entries
    }

    fn names(shelves: &ModelRc<MangaShelf>) -> Vec<(String, usize)> {
        shelves
            .iter()
            .map(|shelf| (shelf.title.to_string(), shelf.entries.row_count()))
            .collect()
    }

    #[test]
    fn a_refresh_keeps_the_shelves_that_are_still_there() {
        let shown = refreshed(
            ModelRc::default(),
            vec![shelf("Reading", &["A", "B"]), shelf("Trending", &["C"])],
        );
        let reading = entries(&shown, 0);
        let trending = entries(&shown, 1);

        let again = refreshed(
            shown.clone(),
            vec![
                shelf("Reading", &["A", "B", "D"]),
                shelf("Local", &["E"]),
                shelf("Trending", &["C"]),
            ],
        );

        assert!(again == shown);
        assert!(entries(&again, 0) == reading);
        assert!(entries(&again, 2) == trending);
        assert_eq!(
            names(&again),
            [
                ("Reading".into(), 3),
                ("Local".into(), 1),
                ("Trending".into(), 1)
            ]
        );

        let fewer = refreshed(again, vec![shelf("Trending", &["C"])]);

        assert!(entries(&fewer, 0) == trending);
        assert_eq!(names(&fewer), [("Trending".into(), 1)]);
    }

    #[test]
    fn other_results_under_the_same_title_are_a_new_shelf() {
        let shown = refreshed(ModelRc::default(), vec![shelf("Results", &["A", "B"])]);
        let before = entries(&shown, 0);

        let searched = refreshed(shown, vec![shelf("Results", &["C"])]);

        assert!(entries(&searched, 0) != before);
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
