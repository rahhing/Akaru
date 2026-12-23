use std::{
    cell::RefCell,
    collections::{BTreeSet, HashSet},
};

use akaru_app::SavedCardKey;

type SessionCard = (i32, i32, String);

#[derive(Default)]
pub struct Concealed {
    kept: RefCell<BTreeSet<SavedCardKey>>,
    session: RefCell<HashSet<SessionCard>>,
}

impl Concealed {
    pub fn reset(&self, kept: BTreeSet<SavedCardKey>) {
        self.kept.replace(kept);
        self.session.borrow_mut().clear();
    }

    pub fn keep(&self, kept: BTreeSet<SavedCardKey>) {
        self.kept.replace(kept);
    }

    pub fn toggle_for_session(&self, card: SessionCard) {
        let mut session = self.session.borrow_mut();

        if !session.remove(&card) {
            session.insert(card);
        }
    }

    pub fn holds(&self, key: &SavedCardKey) -> bool {
        self.kept.borrow().contains(key)
    }

    pub fn holds_card(&self, owner: i32, id: i32, title: &str) -> bool {
        let session = self.session.borrow();

        !session.is_empty() && session.contains(&(owner, id, title.to_owned()))
    }

    pub fn holds_some(&self) -> bool {
        !self.kept.borrow().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::AniListId;

    use super::*;

    #[test]
    fn a_session_card_shows_again_and_a_new_profile_starts_clean() {
        let concealed = Concealed::default();
        let key = SavedCardKey::Manga(AniListId::new(7));

        concealed.keep(BTreeSet::from([key.clone()]));
        concealed.toggle_for_session((6, 3, "Novel".into()));

        assert!(concealed.holds(&key));
        assert!(concealed.holds_card(6, 3, "Novel"));
        assert!(!concealed.holds_card(6, 3, "Another novel"));

        concealed.toggle_for_session((6, 3, "Novel".into()));

        assert!(!concealed.holds_card(6, 3, "Novel"));

        concealed.toggle_for_session((6, 3, "Novel".into()));
        concealed.reset(BTreeSet::new());

        assert!(!concealed.holds_some());
        assert!(!concealed.holds_card(6, 3, "Novel"));
    }
}
