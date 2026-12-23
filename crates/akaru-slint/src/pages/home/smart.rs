use akaru_app::{ShelfPick, SmartShelf, TitleKind, ViewUpdate};

use super::*;
use crate::SmartHome;

#[derive(Default)]
pub(super) struct State {
    pins: RefCell<Vec<SmartShelf>>,
    pub(super) rails: RefCell<Vec<Rail>>,
    rule: RefCell<SmartShelf>,
    picks: RefCell<Vec<ShelfPick>>,
    offset: Cell<usize>,
    loading: Cell<bool>,
    again: Cell<bool>,
}

fn label(rule: &SmartShelf) -> String {
    let mut parts = Vec::new();
    if rule.unstarted {
        parts.push("Not started".to_owned());
    }
    if rule.finished {
        parts.push("Finished anime".to_owned());
    } else if let Some(kind) = rule.kind {
        parts.push(
            match kind {
                TitleKind::Movie => "Movies",
                TitleKind::Show => "Shows",
                _ => "Anime",
            }
            .to_owned(),
        );
    }
    if rule.mood != 0 {
        parts.push(rule.mood_label().to_owned());
    }
    if rule.minutes != 0 {
        parts.push(format!(
            "Up to {}",
            crate::text::length(rule.minutes.into())
        ));
    }
    if rule.offline {
        parts.push("Saved offline".to_owned());
    }
    if parts.is_empty() {
        "Ready to play".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn choose<'a>(
    picks: &'a [ShelfPick],
    rule: &SmartShelf,
    offset: usize,
    limit: usize,
) -> Vec<&'a ShelfPick> {
    let mut seen = std::collections::HashSet::new();
    if offset == 0 {
        return picks
            .iter()
            .filter(|pick| rule.matches(pick) && seen.insert(&pick.card.key))
            .take(limit)
            .collect();
    }
    let mut matches: Vec<_> = picks
        .iter()
        .filter(|pick| rule.matches(pick) && seen.insert(&pick.card.key))
        .collect();
    if !matches.is_empty() {
        let start = offset % matches.len();
        matches.rotate_left(start);
    }
    matches.truncate(limit);
    matches
}

impl HomeController {
    pub(super) fn connect_smart(self: &Rc<Self>, ui: &AppWindow) {
        let tools = ui.global::<SmartHome>();
        let weak = Rc::downgrade(self);
        tools.on_adjust(move |action| {
            if let Some(home) = weak.upgrade() {
                home.adjust(action);
            }
        });
        let weak = Rc::downgrade(self);
        tools.on_refresh(move || {
            if let Some(home) = weak.upgrade() {
                home.refresh_smart();
            }
        });
        if let Ok(pins) = self.ctx.app.smart_shelves() {
            self.smart.pins.replace(pins);
        }
        if let Ok(view) = self.ctx.app.library_events() {
            let ui = self.ctx.ui.clone();
            if let Ok(binding) = view.subscribe_with(move |update| {
                if matches!(update, ViewUpdate::Diffs(_)) {
                    let _ =
                        ui.upgrade_in_event_loop(|ui| ui.global::<SmartHome>().invoke_refresh());
                }
            }) {
                self.bindings.borrow_mut().push(Box::new(binding));
            }
        }
        self.refresh_smart();
    }

    pub(super) fn refresh_smart(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<HomeData>();
        if data.get_panel() < 4 && self.smart.pins.borrow().is_empty() {
            return;
        }
        if self.smart.loading.replace(true) {
            self.smart.again.set(true);
            return;
        }
        let app = self.ctx.app.clone();
        let offline = self.ctx.offline.get();
        let profile = app.active_profile().map(|p| p.id);
        let weak = Rc::downgrade(self);
        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || app.shelf_candidates(offline)).await },
            move |result| {
                let Some(home) = weak.upgrade() else { return };
                home.smart.loading.set(false);
                if home.ctx.app.active_profile().map(|p| p.id) != profile {
                    return;
                }
                match result {
                    Ok(picks) => {
                        home.smart.picks.replace(picks);
                        home.refresh_pins();
                        home.show_smart();
                    }
                    Err(_) => home
                        .ctx
                        .toast("Couldn’t read your library. Close this and try again."),
                }
                if home.smart.again.replace(false) {
                    home.refresh_smart();
                }
            },
        );
    }

    fn refresh_pins(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let picks = self.smart.picks.borrow();
        let rails = self
            .smart
            .pins
            .borrow()
            .iter()
            .enumerate()
            .map(|(index, rule)| {
                let model = DiffModel::new();
                model.apply(ViewUpdate::Snapshot(
                    choose(&picks, rule, 0, 20)
                        .into_iter()
                        .map(|pick| self.ctx.cards.poster(&pick.card, Fetch::Now))
                        .collect(),
                ));
                Rail {
                    row: focus::row(100 + index as i32),
                    kind: None,
                    library: None,
                    title: label(rule),
                    empty: RefCell::new("Nothing matches yet.".to_owned()),
                    loading: Cell::new(false),
                    failed: Cell::new(false),
                    model,
                    wide: DiffModel::new(),
                }
            })
            .collect();
        self.smart.rails.replace(rails);
        self.display_layout(&ui.global::<HomeData>());
        self.rebuild();
    }

    pub(super) fn start_smart(self: &Rc<Self>, panel: i32) {
        self.smart.rule.replace(if panel == 5 {
            SmartShelf {
                minutes: 120,
                ..Default::default()
            }
        } else {
            self.smart
                .pins
                .borrow()
                .first()
                .cloned()
                .unwrap_or_default()
        });
        self.smart.offset.set(0);
        self.show_smart();
        self.refresh_smart();
        if self.smart.picks.borrow().is_empty() {
            self.set_panel_rows(Vec::new(), "Looking through your library…", "");
        }
    }

    fn show_smart(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let panel = ui.global::<HomeData>().get_panel();
        if panel < 4 {
            return;
        }
        let tools = ui.global::<SmartHome>();
        let rule = self.smart.rule.borrow();
        let pins = self.smart.pins.borrow();
        tools.set_mood(rule.mood_label().into());
        tools.set_time_label(if rule.minutes == 0 {
            "Any length".into()
        } else {
            format!("Up to {}", crate::text::length(rule.minutes.into())).into()
        });
        tools.set_type_label(
            if rule.finished {
                "Finished anime"
            } else {
                match rule.kind {
                    None => "Everything",
                    Some(TitleKind::Movie) => "Movies",
                    Some(TitleKind::Show) => "Shows",
                    _ => "Anime",
                }
            }
            .into(),
        );
        tools.set_offline(rule.offline);
        tools.set_unstarted(rule.unstarted);
        tools.set_pinned(pins.contains(&rule));
        tools.set_pin_count(pins.len() as i32);
        let picks = self.smart.picks.borrow();
        let items = choose(
            &picks,
            &rule,
            self.smart.offset.get(),
            if panel == 5 { 3 } else { 20 },
        )
        .into_iter()
        .map(|pick| {
            let time = pick
                .minutes
                .map(|m| {
                    format!(
                        " · {}{}",
                        crate::text::length(m),
                        if pick.card.progress.is_some() {
                            " left"
                        } else {
                            ""
                        }
                    )
                })
                .unwrap_or_default();
            QueueItem {
                key: pick.card.key.clone(),
                title: format!(
                    "{}{} · {}",
                    pick.card.title,
                    time,
                    if pick.local { "This device" } else { "Server" }
                ),
            }
        })
        .collect();
        self.set_panel_rows(
            items,
            "Nothing matches. Try another mood or any length.",
            "",
        );
    }

    fn adjust(self: &Rc<Self>, action: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let panel = ui.global::<HomeData>().get_panel();
        if panel < 4 || self.panel_busy.get() {
            return;
        }
        if action == 5 {
            self.toggle_pin();
            return;
        }
        let mut rule = self.smart.rule.borrow_mut();
        if action != 6 {
            self.smart.offset.set(0);
        }
        match action {
            0 => rule.mood = ((usize::from(rule.mood) + 1) % SmartShelf::MOODS.len()) as u8,
            1 => {
                let times = SmartShelf::TIMES;
                let index = times
                    .iter()
                    .position(|t| *t == rule.minutes)
                    .unwrap_or_default();
                rule.minutes = times[(index + 1) % times.len()];
            }
            2 => match (rule.kind, rule.finished) {
                (None, _) => rule.kind = Some(TitleKind::Movie),
                (Some(TitleKind::Movie), _) => rule.kind = Some(TitleKind::Show),
                (Some(TitleKind::Show), _) => rule.kind = Some(TitleKind::Anime),
                (Some(TitleKind::Anime), false) => rule.finished = true,
                _ => {
                    rule.kind = None;
                    rule.finished = false;
                }
            },
            3 => rule.unstarted = !rule.unstarted,
            4 => rule.offline = !rule.offline,
            6 => self
                .smart
                .offset
                .set(self.smart.offset.get().wrapping_add(3)),
            7 => {
                let pins = self.smart.pins.borrow();
                let next = pins
                    .iter()
                    .position(|pin| pin == &*rule)
                    .map_or(0, |i| i + 1);
                *rule = pins.get(next).cloned().unwrap_or_default();
            }
            _ => return,
        }
        drop(rule);
        self.show_smart();
    }

    fn toggle_pin(self: &Rc<Self>) {
        let Some(profile) = self.ctx.app.active_profile() else {
            self.ctx.toast("Choose a profile to pin a shelf.");
            return;
        };
        let rule = self.smart.rule.borrow().clone();
        let mut pins = self.smart.pins.borrow().clone();
        let removing = pins.contains(&rule);
        if removing {
            pins.retain(|p| p != &rule);
        } else if pins.len() >= 8 {
            self.ctx
                .toast("You can pin eight shelves. Unpin one first.");
            return;
        } else {
            pins.push(rule);
        }
        if !self.begin_panel_work() {
            return;
        }
        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();
        self.ctx.spawn(
            async move {
                app.save_smart_shelves(profile.id, pins.clone())
                    .await
                    .map(|()| pins)
            },
            move |result| {
                let Some(home) = weak.upgrade() else { return };
                home.end_panel_work();
                match result {
                    Ok(pins) => {
                        home.smart.pins.replace(pins);
                        home.refresh_pins();
                        home.show_smart();
                        home.ctx.toast(if removing {
                            "Shelf removed from Home"
                        } else {
                            "Shelf pinned to Home"
                        });
                    }
                    Err(_) => home.ctx.toast("Couldn’t save this shelf. Try again."),
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tonight_picks_three_distinct_playable_titles_then_rotates() {
        let picks = akaru_app::App::synthetic().unwrap().shelf_candidates(true);
        let rule = SmartShelf {
            minutes: 45,
            unstarted: true,
            ..Default::default()
        };
        let first = choose(&picks, &rule, 0, 3);
        let second = choose(&picks, &rule, 3, 3);
        assert_eq!((first.len(), second.len()), (3, 3));
        assert!(
            first.iter().all(|p| p.local
                && p.minutes.is_some_and(|m| m <= 45)
                && p.card.progress.is_none())
        );
        assert!(
            first
                .iter()
                .all(|a| second.iter().all(|b| a.card.key != b.card.key))
        );
    }
}
