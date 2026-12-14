//! Profile-local actions never mutate provider lists or persist transient row indices.
use super::{MetadataUi, Page, item};
use crate::{AppWindow, MetadataData, TitleMenu, TitleMenuItem, pages::Command};
use akaru_app::{CardPreferences, MediaAction, SavedCardKey, TitleKey};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{collections::HashSet, rc::Rc};

const DETAILS: i32 = 100;
const PLAY: i32 = 101;
const SOURCES: i32 = 102;
const SAVE: i32 = 103;
const HIDE: i32 = 104;
const MORE: i32 = 105;
const LIST: i32 = 106;
const NEXT: i32 = 107;
const PREVIOUS: i32 = 108;
const SAVED: i32 = 200;
const PAGE_SIZE: usize = 6;

#[derive(Clone)]
struct Card {
    owner: i32,
    id: i32,
    title: String,
    destination: Option<Page>,
    at: (f32, f32),
}

#[derive(Default)]
pub(super) struct Actions {
    active: Option<Card>,
    cards: CardPreferences,
    writable: bool,
    writing: bool,
    hidden: HashSet<(i32, i32, String)>,
    offset: usize,
}

fn stable(page: &Page) -> Option<SavedCardKey> {
    match page {
        Page::Title(key) => Some(SavedCardKey::Title(key.clone())),
        Page::MangaTitle(id) => Some(SavedCardKey::Manga(*id)),
        _ => None,
    }
}

fn toggle(cards: &mut CardPreferences, key: SavedCardKey, title: String) -> bool {
    if let Some(index) = cards
        .saved
        .iter()
        .position(|(existing, _)| existing == &key)
    {
        cards.saved.remove(index);
        false
    } else {
        cards.saved.insert(0, (key, title));
        true
    }
}

impl MetadataUi {
    pub(super) fn bind_saved(self: &Rc<Self>, ui: &AppWindow) {
        let weak = Rc::downgrade(self);
        ui.global::<TitleMenu>().on_show_saved(move |x, y| {
            if let Some(this) = weak.upgrade() {
                this.quick.borrow_mut().active = Some(Card {
                    owner: -1,
                    id: -1,
                    title: String::new(),
                    destination: None,
                    at: (x, y),
                });
                this.pick_quick(LIST);
            }
        });
    }

    pub(crate) fn hidden(
        &self,
        owner: i32,
        id: i32,
        title: &str,
        resolve: impl FnOnce() -> Option<Page>,
    ) -> bool {
        let state = self.quick.borrow();
        (!state.hidden.is_empty() && state.hidden.contains(&(owner, id, title.to_owned())))
            || (!state.cards.hidden.is_empty()
                && resolve()
                    .as_ref()
                    .and_then(stable)
                    .is_some_and(|key| state.cards.hidden.contains(&key)))
    }

    pub(super) fn reset_quick(&self) {
        let stored = self.ctx.app.card_preferences();
        self.quick.replace(Actions {
            writable: stored.is_ok(),
            cards: stored.unwrap_or_default(),
            ..Actions::default()
        });
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<TitleMenu>().set_open(false);
            self.publish_cards(&ui);
        }
    }

    fn publish_cards(&self, ui: &AppWindow) {
        let menu = ui.global::<TitleMenu>();
        let count = self.quick.borrow().cards.saved.len();
        menu.set_saved_count(i32::try_from(count).unwrap_or(i32::MAX));
        menu.set_revision(menu.get_revision().wrapping_add(1));
    }

    fn persist(self: &Rc<Self>, cards: CardPreferences, message: &'static str) {
        let Some(profile) = self.profile.borrow().clone().flatten() else {
            return;
        };
        let mut state = self.quick.borrow_mut();
        if state.writing || !state.writable {
            drop(state);
            self.ctx.toast("Please try again in a moment.");
            return;
        }
        state.writing = true;
        drop(state);
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let expected = profile.clone();
        self.ctx.spawn(
            async move { app.set_card_preferences(expected, cards).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                if this.profile.borrow().as_ref().and_then(Option::as_ref) != Some(&profile)
                    || this.ctx.app.active_profile().map(|p| p.id).as_ref() != Some(&profile)
                {
                    return;
                }
                this.quick.borrow_mut().writing = false;
                if result.is_err() {
                    this.ctx.toast("Could not save your card changes.");
                    return;
                }
                let Ok(cards) = this.ctx.app.card_preferences() else {
                    this.quick.borrow_mut().writable = false;
                    this.ctx
                        .toast("Changes saved. Reopen Akaru to refresh your list.");
                    return;
                };
                this.quick.borrow_mut().cards = cards;
                if let Some(ui) = this.ctx.ui.upgrade() {
                    this.publish_cards(&ui);
                }
                this.ctx.toast(message);
            },
        );
    }

    pub(crate) fn quick(
        &self,
        owner: i32,
        id: i32,
        title: &str,
        at: (f32, f32),
        destination: Option<Page>,
    ) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let mut rows = vec![item(
            DETAILS,
            if owner == 6 { "Play episode" } else { "Open" },
            0,
            false,
        )];
        let state = self.quick.borrow();
        if let Some(Page::Title(key)) = &destination {
            let playable = self.ctx.app.actions(key).is_ok_and(|actions| {
                actions
                    .iter()
                    .any(|a| a.availability.is_ok() && matches!(a.action, MediaAction::Play { .. }))
            });
            if playable {
                rows.push(item(PLAY, "Play / resume", 0, false));
            }
            if playable || matches!(key, TitleKey::AniList(_)) {
                rows.push(item(SOURCES, "Play from…", 0, false));
            }
        } else if owner == 6 {
            rows.push(item(SOURCES, "Play from…", 0, false));
        }
        if let Some(key) = destination.as_ref().and_then(stable) {
            if state.writable {
                let saved = state.cards.saved.iter().any(|(k, _)| k == &key);
                rows.push(item(
                    SAVE,
                    if saved {
                        "Remove from saved"
                    } else {
                        "Save to My Lists"
                    },
                    5,
                    true,
                ));
                rows.push(item(
                    HIDE,
                    if state.cards.hidden.contains(&key) {
                        "Reveal card"
                    } else {
                        "Hide card"
                    },
                    4,
                    false,
                ));
            }
        } else {
            let hidden = state.hidden.contains(&(owner, id, title.to_owned()));
            rows.push(item(
                HIDE,
                if hidden {
                    "Reveal card"
                } else {
                    "Hide for this session"
                },
                4,
                false,
            ));
        }
        if !state.cards.saved.is_empty() {
            rows.push(item(
                LIST,
                &format!("Saved in Akaru ({})", state.cards.saved.len()),
                0,
                false,
            ));
        }
        if owner == 1 || (owner == 0 && self.ctx.cards.key(id).is_some()) {
            rows.push(item(
                MORE,
                if owner == 1 {
                    "List options…"
                } else {
                    "Metadata & watch status…"
                },
                1,
                true,
            ));
        }
        drop(state);
        self.quick.borrow_mut().active = Some(Card {
            owner,
            id,
            title: title.to_owned(),
            destination,
            at,
        });
        Self::show_actions(&ui, title, at, rows);
    }

    fn show_actions(ui: &AppWindow, title: &str, at: (f32, f32), rows: Vec<TitleMenuItem>) {
        let data = ui.global::<MetadataData>();
        data.set_menu_title(title.into());
        data.set_menu_detail(Default::default());
        data.set_menu_items(ModelRc::new(VecModel::from(rows)));
        let menu = ui.global::<TitleMenu>();
        menu.set_x(at.0);
        menu.set_y(at.1);
        menu.set_open(true);
    }

    pub(super) fn pick_quick(self: &Rc<Self>, choice: i32) -> bool {
        if choice < DETAILS {
            return false;
        }
        let Some(ui) = self.ctx.ui.upgrade() else {
            return true;
        };
        let Some(card) = self.quick.borrow().active.clone() else {
            return true;
        };
        let Card {
            owner,
            id,
            title,
            destination,
            at,
        } = card;
        match choice {
            DETAILS => match owner {
                1 => ui.global::<crate::MyListsData>().invoke_open_row(id),
                2 => ui.global::<crate::MangaData>().invoke_select(id),
                3 => ui.global::<crate::SearchData>().invoke_open_row(id),
                4 => ui.global::<crate::PlexDiscoverData>().invoke_select(id),
                5 => ui.global::<crate::SeerrData>().invoke_open_preview(id),
                6 => ui.global::<crate::TitleData>().invoke_play_episode(id),
                _ => ui.invoke_open_title(id),
            },
            PLAY => {
                if let Some(Page::Title(key)) = destination {
                    self.ctx.open(Page::resume(key, Some(title)));
                }
            }
            SOURCES if owner == 6 => ui.global::<crate::TitleData>().invoke_play_from(id),
            SOURCES => {
                if let Some(page) = destination {
                    self.ctx.command(Command::Sources(page));
                }
            }
            SAVE => {
                if let Some(key) = destination.as_ref().and_then(stable) {
                    let mut cards = self.quick.borrow().cards.clone();
                    let saved = toggle(&mut cards, key, title);
                    self.persist(
                        cards,
                        if saved {
                            "Saved in My Lists."
                        } else {
                            "Removed from saved titles."
                        },
                    );
                }
            }
            HIDE => {
                if let Some(key) = destination.as_ref().and_then(stable) {
                    let mut cards = self.quick.borrow().cards.clone();
                    let revealed = cards.hidden.remove(&key);
                    if !revealed {
                        cards.hidden.insert(key);
                    }
                    self.persist(
                        cards,
                        if revealed {
                            "Card revealed."
                        } else {
                            "Card hidden. Right-click it to reveal."
                        },
                    );
                    return true;
                }
                let key = (owner, id, title);
                let mut state = self.quick.borrow_mut();
                if !state.hidden.remove(&key) {
                    state.hidden.insert(key);
                }
                drop(state);
                let menu = ui.global::<TitleMenu>();
                menu.set_revision(menu.get_revision().wrapping_add(1));
            }
            MORE if owner == 1 => {
                ui.global::<crate::MyListsData>()
                    .invoke_show_menu(id, title.into(), at.0, at.1)
            }
            MORE => self.request(id, &title, at.0, at.1),
            LIST | NEXT | PREVIOUS => {
                let mut state = self.quick.borrow_mut();
                state.offset = match choice {
                    NEXT => state.offset + PAGE_SIZE,
                    PREVIOUS => state.offset.saturating_sub(PAGE_SIZE),
                    _ => 0,
                };
                let mut rows = Vec::new();
                if state.offset > 0 {
                    rows.push(item(PREVIOUS, "Previous", 0, false));
                }
                for (i, (_, name)) in state
                    .cards
                    .saved
                    .iter()
                    .enumerate()
                    .skip(state.offset)
                    .take(PAGE_SIZE)
                {
                    rows.push(item(SAVED + i as i32, name, 0, false));
                }
                if state.offset + PAGE_SIZE < state.cards.saved.len() {
                    rows.push(item(NEXT, "Next", 0, false));
                }
                drop(state);
                Self::show_actions(&ui, "Saved in Akaru", at, rows);
            }
            index if index >= SAVED => {
                let selected = self
                    .quick
                    .borrow()
                    .cards
                    .saved
                    .get((index - SAVED) as usize)
                    .cloned();
                if let Some((page, _)) = selected {
                    self.ctx.open(match page {
                        SavedCardKey::Title(key) => Page::Title(key),
                        SavedCardKey::Manga(id) => Page::MangaTitle(id),
                    });
                }
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_titles_use_route_identity_not_label_or_position() {
        let mut cards = CardPreferences::default();
        for id in [1, 2] {
            assert!(toggle(
                &mut cards,
                SavedCardKey::Manga(akaru_app::AniListId::new(id)),
                "Same title".into()
            ));
        }
        assert!(!toggle(
            &mut cards,
            SavedCardKey::Manga(akaru_app::AniListId::new(1)),
            "Renamed".into()
        ));
        assert_eq!(
            cards.saved[0].0,
            SavedCardKey::Manga(akaru_app::AniListId::new(2))
        );
        assert_eq!(stable(&Page::Home), None);
    }
}
