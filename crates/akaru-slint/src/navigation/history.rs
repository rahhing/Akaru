use super::{page::Page, place::Place, play::PlayRequest};

#[derive(Clone, Debug)]
pub struct Entry<S> {
    pub page: Page,
    pub state: S,
}

#[derive(Clone, Debug)]
pub struct History<S> {
    back: Vec<Entry<S>>,
    current: Entry<S>,
    forward: Vec<Entry<S>>,
}

impl<S: Default> History<S> {
    pub fn new(page: Page) -> Self {
        Self {
            back: Vec::new(),
            current: Entry {
                page,
                state: S::default(),
            },
            forward: Vec::new(),
        }
    }

    pub fn current(&self) -> &Page {
        &self.current.page
    }

    pub fn previous(&self) -> Option<&Page> {
        self.back.last().map(|entry| &entry.page)
    }

    pub fn depth(&self) -> usize {
        self.back.len()
    }

    pub fn place(&self) -> Place {
        std::iter::once(&self.current)
            .chain(self.back.iter().rev())
            .find_map(|entry| entry.page.place())
            .unwrap_or(Place::Home)
    }

    pub fn push(&mut self, page: Page, leaving: S) {
        let previous = std::mem::replace(
            &mut self.current,
            Entry {
                page,
                state: S::default(),
            },
        );

        if !matches!(previous.page, Page::Player(PlayRequest::Streaming { .. })) {
            self.back.push(Entry {
                page: previous.page,
                state: leaving,
            });
        }
        self.forward.clear();
    }

    pub fn replace(&mut self, page: Page) {
        self.current = Entry {
            page,
            state: S::default(),
        };
    }

    pub fn return_to_title(&mut self, page: Page) -> Option<S> {
        self.forward.clear();

        let saved = if self.back.last().is_some_and(|entry| entry.page == page) {
            self.back.pop().map(|entry| entry.state)
        } else {
            None
        };

        self.replace(page);
        saved
    }

    pub fn back(&mut self, leaving: S) -> Option<S> {
        let restored = self.back.pop()?;

        Some(self.swap(restored, leaving, Side::Forward))
    }

    pub fn forward(&mut self, leaving: S) -> Option<S> {
        let restored = self.forward.pop()?;

        Some(self.swap(restored, leaving, Side::Back))
    }

    fn swap(&mut self, restored: Entry<S>, leaving: S, keep_on: Side) -> S {
        let previous = std::mem::replace(
            &mut self.current,
            Entry {
                page: restored.page,
                state: S::default(),
            },
        );

        if matches!(previous.page, Page::Player(PlayRequest::Streaming { .. })) {
            return restored.state;
        }

        let kept = Entry {
            page: previous.page,
            state: leaving,
        };

        match keep_on {
            Side::Back => self.back.push(kept),
            Side::Forward => self.forward.push(kept),
        }

        restored.state
    }
}

enum Side {
    Back,
    Forward,
}
