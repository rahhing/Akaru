use std::rc::Rc;

use akaru_app::{CardPreferences, MediaAction, SavedCardKey, TitleKey};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{super::title::mark_label, MetadataUi, Page, item};
use crate::{
    AppWindow, MenuIcon, MetadataData, TitleData, TitleMenu, TitleMenuItem, form,
    pages::{Command, search::view},
};

const DETAILS: i32 = 100;
const PLAY: i32 = 101;
const SOURCES: i32 = 102;
const SAVE: i32 = 103;
const HIDE: i32 = 104;
const MORE: i32 = 105;
const LIST: i32 = 106;
const NEXT: i32 = 107;
const PREVIOUS: i32 = 108;
const WATCHED: i32 = 109;
const UNWATCHED: i32 = 110;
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
    offset: usize,
    displayed: Vec<SavedCardKey>,
}

impl Actions {
    fn saved_menu(&mut self, choice: i32) -> Vec<TitleMenuItem> {
        let last = self.cards.saved.len().saturating_sub(1) / PAGE_SIZE * PAGE_SIZE;

        self.offset = match choice {
            NEXT => self.offset + PAGE_SIZE,
            PREVIOUS => self.offset.saturating_sub(PAGE_SIZE),
            _ => 0,
        }
        .min(last);
        self.displayed.clear();

        let mut rows = Vec::new();

        if self.offset > 0 {
            rows.push(item(PREVIOUS, "Previous", MenuIcon::Earlier, false));
        }
        for (index, (key, name)) in self
            .cards
            .saved
            .iter()
            .skip(self.offset)
            .take(PAGE_SIZE)
            .enumerate()
        {
            self.displayed.push(key.clone());
            rows.push(item(SAVED + index as i32, name, MenuIcon::Save, false));
        }
        if self.offset + PAGE_SIZE < self.cards.saved.len() {
            rows.push(item(NEXT, "Next", MenuIcon::Open, false));
        }
        rows
    }
}

fn visibility(hidden: bool) -> MenuIcon {
    if hidden {
        MenuIcon::Show
    } else {
        MenuIcon::Hide
    }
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
    pub(super) fn bind_title_saved(self: &Rc<Self>, ui: &AppWindow) {
        let title = ui.global::<crate::TitleData>();
        let weak = Rc::downgrade(self);

        title.on_saved(move |id, _| {
            let Some(this) = weak.upgrade() else {
                return false;
            };
            let Some(key) = this.ctx.cards.key(id) else {
                return false;
            };
            let saved = SavedCardKey::Title(key);

            this.quick
                .borrow()
                .cards
                .saved
                .iter()
                .any(|(key, _)| *key == saved)
        });

        let weak = Rc::downgrade(self);

        title.on_toggle_saved(move || {
            let Some(this) = weak.upgrade() else { return };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };
            let header = ui.global::<crate::TitleData>().get_header();

            let Some(key) = this.ctx.cards.key(header.id) else {
                return;
            };
            let mut cards = this.quick.borrow().cards.clone();

            let saved = toggle(
                &mut cards,
                SavedCardKey::Title(key),
                header.title.to_string(),
            );

            this.persist(
                cards,
                if saved {
                    "Saved to My lists"
                } else {
                    "Removed from My lists"
                },
            );
        });
    }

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
        let concealed = &self.ctx.cards.concealed;

        concealed.holds_card(owner, id, title)
            || (concealed.holds_some()
                && resolve()
                    .as_ref()
                    .and_then(stable)
                    .is_some_and(|key| concealed.holds(&key)))
    }

    pub(super) fn reset_quick(&self) {
        let stored = self.ctx.app.card_preferences();
        let writable = stored.is_ok();
        let cards = stored.unwrap_or_default();

        self.ctx.cards.concealed.reset(cards.hidden.clone());
        self.quick.replace(Actions {
            writable,
            cards,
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
            self.ctx.toast("That didn’t work. Try again in a moment.");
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
                    this.ctx.toast("Couldn’t save the change. Try again.");
                    return;
                }

                let Ok(cards) = this.ctx.app.card_preferences() else {
                    this.quick.borrow_mut().writable = false;
                    this.ctx
                        .toast("Saved. Your list updates the next time you open Akaru.");
                    return;
                };

                this.ctx.cards.concealed.keep(cards.hidden.clone());
                this.quick.borrow_mut().cards = cards;
                if let Some(ui) = this.ctx.ui.upgrade() {
                    this.publish_cards(&ui);
                }
                this.ctx.command(Command::ConcealedChanged);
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
            if owner == 6 {
                MenuIcon::Play
            } else {
                MenuIcon::Open
            },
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
                rows.push(item(
                    PLAY,
                    &view::start_label(&self.ctx, key),
                    MenuIcon::Play,
                    false,
                ));
            }
            if playable || matches!(key, TitleKey::AniList(_)) {
                rows.push(item(SOURCES, "Play from…", MenuIcon::Sources, false));
            }
        } else if owner == 6 {
            rows.push(item(SOURCES, "Play from…", MenuIcon::Sources, false));
            if let Some(watched) = self.episode_mark(&ui, id) {
                rows.push(item(
                    if watched { UNWATCHED } else { WATCHED },
                    mark_label(!watched),
                    MenuIcon::Done,
                    false,
                ));
            }
        }
        if let Some(key) = destination.as_ref().and_then(stable) {
            if state.writable {
                let saved = state.cards.saved.iter().any(|(k, _)| k == &key);

                rows.push(item(
                    SAVE,
                    if saved {
                        "Remove from My lists"
                    } else {
                        "Save to My lists"
                    },
                    MenuIcon::Save,
                    true,
                ));

                let hidden = state.cards.hidden.contains(&key);

                rows.push(item(
                    HIDE,
                    if hidden {
                        "Show this title"
                    } else {
                        "Hide this title"
                    },
                    visibility(hidden),
                    false,
                ));
            }
        } else {
            let hidden = self.ctx.cards.concealed.holds_card(owner, id, title);

            rows.push(item(
                HIDE,
                if hidden {
                    "Show this title"
                } else {
                    "Hide for this session"
                },
                visibility(hidden),
                false,
            ));
        }
        if !state.cards.saved.is_empty() {
            rows.push(item(
                LIST,
                &format!("Saved in Akaru ({})", state.cards.saved.len()),
                MenuIcon::List,
                false,
            ));
        }
        if owner == 1 || (owner == 0 && self.ctx.cards.key(id).is_some()) {
            rows.push(item(
                MORE,
                if owner == 1 {
                    "List options…"
                } else {
                    "Details and watch status…"
                },
                MenuIcon::More,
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

    fn episode_mark(&self, ui: &AppWindow, id: i32) -> Option<bool> {
        if !form::is_touched(&self.ctx.ui) || self.ctx.is_offline() {
            return None;
        }

        let key = self.ctx.cards.key(id)?;
        let kept = self.ctx.app.server_item_watched(&key)?;

        Some(
            ui.global::<TitleData>()
                .get_episodes()
                .iter()
                .find(|row| row.key == id)
                .map_or(kept, |row| row.watched),
        )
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
            DETAILS if destination.is_some() => {
                if let Some(page) = destination {
                    self.ctx.open(page);
                }
            }
            DETAILS => match owner {
                1 => ui.global::<crate::MyListsData>().invoke_open_row(id),
                2 => ui.global::<crate::MangaData>().invoke_select(id),
                3 => ui.global::<crate::SearchData>().invoke_open_row(id),
                4 => ui.global::<crate::PlexDiscoverData>().invoke_select(id),
                5 => ui.global::<crate::SeerrData>().invoke_open_preview(id),
                6 => ui.global::<crate::TitleData>().invoke_play_episode(id),
                7 => ui.global::<crate::ScheduleData>().invoke_open_entry(id),
                _ => ui.invoke_open_title(id),
            },
            PLAY => {
                if let Some(Page::Title(key)) = destination {
                    self.ctx.open(view::start_page(&self.ctx, key, None, title));
                }
            }
            SOURCES if owner == 6 => ui.global::<TitleData>().invoke_play_from(id),
            WATCHED | UNWATCHED => ui
                .global::<TitleData>()
                .invoke_mark_episode(id, choice == WATCHED),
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
                            "Saved to My lists"
                        } else {
                            "Removed from My lists"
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
                            "Title shown"
                        } else if form::is_touched(&self.ctx.ui) {
                            "Title hidden. Hold it to show it again."
                        } else {
                            "Title hidden. Right-click it to show it again."
                        },
                    );
                    return true;
                }

                let menu = ui.global::<TitleMenu>();

                self.ctx
                    .cards
                    .concealed
                    .toggle_for_session((owner, id, title));
                menu.set_revision(menu.get_revision().wrapping_add(1));
                self.ctx.command(Command::ConcealedChanged);
            }
            MORE if owner == 1 => {
                ui.global::<crate::MyListsData>()
                    .invoke_show_menu(id, title.into(), at.0, at.1)
            }
            MORE => self.request(id, &title, at.0, at.1),
            LIST | NEXT | PREVIOUS => {
                let rows = self.quick.borrow_mut().saved_menu(choice);

                if rows.is_empty() {
                    return true;
                }
                Self::show_actions(&ui, "Saved in Akaru", at, rows);
            }
            index if index >= SAVED => {
                let selected = self
                    .quick
                    .borrow()
                    .displayed
                    .get((index - SAVED) as usize)
                    .cloned();
                if let Some(page) = selected {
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
    fn saved_popup_keeps_visible_identity_during_async_insert_and_shrink() {
        let key = |id| SavedCardKey::Manga(akaru_app::AniListId::new(id));
        let mut state = Actions::default();

        state.cards.saved = (1..=7).map(|id| (key(id), id.to_string())).collect();
        state.saved_menu(LIST);
        toggle(&mut state.cards, key(8), "New".into());

        assert_eq!(state.displayed[0], key(1));

        state.saved_menu(NEXT);

        assert_eq!(state.displayed, [key(6), key(7)]);

        state.cards.saved.truncate(1);
        state.saved_menu(NEXT);

        assert_eq!(state.displayed, [key(8)]);

        state.cards.saved.clear();

        assert!(state.saved_menu(LIST).is_empty());
        assert!(state.displayed.is_empty());
    }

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
