use std::sync::Arc;

pub(crate) struct Lending<T> {
    wanted_by: Option<Arc<T>>,
    held_by: Option<Arc<T>>,
}

pub(crate) struct Lent<T> {
    pub(crate) to: Option<Arc<T>>,
    pub(crate) back_from: Option<Arc<T>>,
}

impl<T> Lending<T> {
    pub(crate) const fn new() -> Self {
        Self {
            wanted_by: None,
            held_by: None,
        }
    }

    pub(crate) fn want(&mut self, player: &Arc<T>) {
        self.wanted_by = Some(Arc::clone(player));
    }

    pub(crate) fn want_no_more(&mut self, player: &Arc<T>) {
        self.wanted_by.take_if(|wants| Arc::ptr_eq(wants, player));
    }

    pub(crate) fn lend(&mut self) -> Lent<T> {
        let to = self.wanted_by.clone();

        Lent {
            back_from: std::mem::replace(&mut self.held_by, to.clone()),
            to,
        }
    }

    pub(crate) fn holder(&self) -> Option<Arc<T>> {
        self.held_by.clone()
    }

    pub(crate) fn take_back(&mut self) -> Option<Arc<T>> {
        self.held_by.take()
    }

    pub(crate) fn forget(&mut self, player: &Arc<T>) {
        self.want_no_more(player);
        self.held_by.take_if(|holds| Arc::ptr_eq(holds, player));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Lending;

    const FILM: &str = "film";
    const TRAILER: &str = "trailer";

    fn players() -> (Arc<&'static str>, Arc<&'static str>) {
        (Arc::new(FILM), Arc::new(TRAILER))
    }

    #[test]
    fn a_film_gets_the_surface_after_a_trailer_had_it() {
        let (film, trailer) = players();
        let mut lending = Lending::new();

        lending.want(&film);

        assert_eq!(lending.lend().to.as_deref(), Some(&FILM));

        lending.want_no_more(&film);

        assert_eq!(lending.take_back().as_deref(), Some(&FILM));

        lending.want(&trailer);

        assert_eq!(lending.lend().to.as_deref(), Some(&TRAILER));

        lending.forget(&trailer);

        lending.want(&film);

        assert_eq!(lending.lend().to.as_deref(), Some(&FILM));
    }

    #[test]
    fn the_player_that_drew_gives_the_surface_back_and_not_the_next_one() {
        let (film, trailer) = players();
        let mut lending = Lending::new();

        lending.want(&film);
        lending.lend();
        lending.want_no_more(&film);
        lending.want(&trailer);

        assert_eq!(lending.holder().as_deref(), Some(&FILM));
        assert_eq!(lending.take_back().as_deref(), Some(&FILM));
        assert_eq!(lending.lend().to.as_deref(), Some(&TRAILER));
    }

    #[test]
    fn a_new_surface_asks_for_the_old_one_first() {
        let (film, trailer) = players();
        let mut lending = Lending::new();

        lending.want(&film);
        lending.lend();
        lending.want(&trailer);

        let lent = lending.lend();

        assert_eq!(lent.back_from.as_deref(), Some(&FILM));
        assert_eq!(lent.to.as_deref(), Some(&TRAILER));
    }

    #[test]
    fn a_surface_nobody_wants_is_lent_to_nobody() {
        let (film, _) = players();
        let mut lending = Lending::new();

        lending.want(&film);
        lending.want_no_more(&film);

        assert!(lending.lend().to.is_none());
        assert!(lending.holder().is_none());
    }

    #[test]
    fn a_player_that_ends_late_takes_nothing_from_the_next_one() {
        let (film, trailer) = players();
        let mut lending = Lending::new();

        lending.want(&film);
        lending.lend();
        lending.forget(&trailer);

        assert_eq!(lending.holder().as_deref(), Some(&FILM));
        assert_eq!(lending.lend().to.as_deref(), Some(&FILM));
    }
}
