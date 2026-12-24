use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::Duration,
};

use akaru_app::{AniListRateLimit, TitleKey, anilist_rate_limit_status};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use tokio::time::Instant;

use crate::{
    AppWindow, NoticeData, NoticeRow, NoticeTone, PageKind, diff_model::sync_rows,
    navigation::Page, pages::Context,
};

#[cfg(test)]
pub const RAIL_NOTICES: i32 = crate::navigation::Place::Notices.key();
const LOOK_FOR_EPISODES: Duration = Duration::from_secs(180);
const HISTORY_LIMIT: usize = 30;
const VISIBLE_TOASTS: usize = 3;
const TOAST_SLOTS: usize = VISIBLE_TOASTS * 2;
const TOAST_FOR: Duration = Duration::from_secs(5);
const WARNING_FOR: Duration = Duration::from_secs(9);

struct Entry {
    pending: Option<(std::sync::Weak<akaru_app::TrackingProfile>, u64)>,
    row: NoticeRow,
    title: Option<TitleKey>,
    expires: Option<Instant>,
    rate_started: Option<Instant>,
}

#[derive(Default)]
struct ToastSlots([i32; TOAST_SLOTS]);

impl ToastSlots {
    fn place(&mut self, toasts: &mut [NoticeRow]) {
        for index in 0..toasts.len() {
            let id = toasts[index].id;
            let slot = self.0.iter().position(|&old| old == id).unwrap_or_else(|| {
                self.0
                    .iter()
                    .enumerate()
                    .filter(|(_, old)| !toasts.iter().any(|toast| toast.id == **old))
                    .min_by_key(|(_, old)| **old)
                    .map_or(0, |(slot, _)| slot)
            });

            self.0[slot] = id;
            toasts[index].slot = slot as i32;
        }
    }
}

#[derive(Default)]
struct History {
    next_id: i32,
    entries: VecDeque<Entry>,
}

impl History {
    fn push(&mut self, mut entry: Entry) {
        self.next_id += 1;
        entry.row.id = self.next_id;
        self.entries.push_front(entry);
        self.entries.truncate(HISTORY_LIMIT);
    }

    fn expire(&mut self, now: Instant) -> bool {
        let mut changed = false;

        for entry in &mut self.entries {
            if entry.expires.is_some_and(|at| at <= now) {
                entry.expires = None;
                changed = true;
            }
        }
        changed
    }

    fn record_rate(&mut self, limit: AniListRateLimit, now: Instant, read: bool) {
        if self
            .entries
            .iter()
            .any(|e| e.rate_started == Some(limit.started))
        {
            return;
        }

        self.push(Entry {
            pending: None,
            row: NoticeRow {
                heading: "AniList needs a short pause".into(),
                detail: "AniList asked Akaru to slow down. What is already loaded still works."
                    .into(),
                tone: NoticeTone::Warning,
                unread: !read,
                ..Default::default()
            },
            title: None,
            expires: Some(now + WARNING_FOR),
            rate_started: Some(limit.started),
        });
    }
}

fn tidy(heading: &str) -> String {
    let heading = heading.trim();
    let shown = match heading.strip_suffix('.') {
        Some(sentence) if !sentence.ends_with('.') && !sentence.contains(". ") => sentence,
        _ => heading,
    };
    let keeps_its_case = ["akaru", "mpv"]
        .iter()
        .any(|name| shown.split_whitespace().next() == Some(name));

    if keeps_its_case {
        shown.to_owned()
    } else {
        crate::text::sentence_start(shown)
    }
}

pub struct Notifications {
    context: RefCell<std::rc::Weak<Context>>,
    ui: slint::Weak<AppWindow>,
    history: RefCell<History>,
    slots: RefCell<ToastSlots>,
    toast_rows: Rc<VecModel<NoticeRow>>,
    history_rows: Rc<VecModel<NoticeRow>>,
    rate: Cell<Option<AniListRateLimit>>,
    last_rate: Cell<Option<Instant>>,
    timer: Timer,
    availability_timer: Timer,
}

impl Notifications {
    pub fn new(ui: &AppWindow) -> Self {
        Self {
            context: RefCell::default(),
            ui: ui.as_weak(),
            history: RefCell::default(),
            slots: RefCell::default(),
            toast_rows: Rc::default(),
            history_rows: Rc::default(),
            rate: Cell::new(None),
            last_rate: Cell::new(None),
            timer: Timer::default(),
            availability_timer: Timer::default(),
        }
    }

    pub fn bind(ctx: &Rc<Context>, ui: &AppWindow, online: bool) {
        *ctx.notices.context.borrow_mut() = Rc::downgrade(ctx);
        Self::restore(ctx);

        let data = ui.global::<NoticeData>();
        let weak = Rc::downgrade(ctx);

        data.on_dismiss(move |id| {
            if let Some(ctx) = weak.upgrade() {
                ctx.notices.dismiss(id);
            }
        });

        let weak = Rc::downgrade(ctx);

        data.on_open_title(move |id| {
            if let Some(ctx) = weak.upgrade() {
                let title = ctx
                    .notices
                    .history
                    .borrow()
                    .entries
                    .iter()
                    .find(|e| e.row.id == id)
                    .and_then(|e| e.title.clone());
                if let Some(title) = title {
                    ctx.notices.dismiss(id);
                    ctx.notices.close();
                    ctx.open(Page::Title(title));
                }
            }
        });

        let weak = Rc::downgrade(ctx);

        data.on_clear(move || {
            if let Some(ctx) = weak.upgrade() {
                ctx.notices.acknowledge(None);
                ctx.notices.clear();
            }
        });

        let weak = Rc::downgrade(ctx);

        data.on_scope_changed(move || {
            if let Some(ctx) = weak.upgrade() {
                ctx.notices.clear();
                ctx.notices.close();
                Self::restore(&ctx);
            }
        });

        let weak = Rc::downgrade(ctx);

        data.on_tick(move || {
            if let Some(ctx) = weak.upgrade() {
                ctx.notices.tick();
            }
        });

        if online {
            let weak = Rc::downgrade(ctx);
            let observer = weak.clone();
            let cursor = Cell::new(0usize);
            let mut last_look = Instant::now();

            ctx.notices.availability_timer.start(
                TimerMode::Repeated,
                LOOK_FOR_EPISODES,
                move || {
                    let Some(ctx) = observer.upgrade() else {
                        return;
                    };

                    let device = ctx.app.device();
                    let condition = device.condition();
                    let pause = condition.pause_between_refreshes(LOOK_FOR_EPISODES);
                    let would_wake_the_radio = device.is_handheld()
                        && ctx
                            .ui
                            .upgrade()
                            .is_some_and(|ui| ui.get_page() == PageKind::Player);

                    if ctx.is_offline()
                        || !condition.shown
                        || would_wake_the_radio
                        || last_look.elapsed() + LOOK_FOR_EPISODES / 2 < pause
                    {
                        return;
                    }

                    last_look = Instant::now();

                    let app = ctx.app.clone();
                    let weak = Rc::downgrade(&ctx);
                    let index = cursor.get();

                    cursor.set(index.wrapping_add(1));
                    ctx.spawn(
                        async move {
                            let profile = app.tracking().ok()?;
                            let (n, key, title) = tokio::time::timeout(
                                Duration::from_secs(35),
                                app.check_availability_alert(index),
                            )
                            .await
                            .ok()??;
                            Some((profile, n, key, title))
                        },
                        move |result| {
                            let Some((profile, n, key, title)) = result else {
                                return;
                            };
                            let Some(ctx) = weak.upgrade() else { return };
                            if ctx
                                .app
                                .tracking()
                                .is_ok_and(|current| std::sync::Arc::ptr_eq(&current, &profile))
                            {
                                ctx.notices.push_inner(
                                    Some((std::sync::Arc::downgrade(&profile), n)),
                                    &format!("Now available: {title}"),
                                    Some(key),
                                    NoticeTone::Success,
                                );
                            }
                        },
                    );
                },
            );

            let mut receiver = anilist_rate_limit_status();

            let _task = slint::spawn_local(async move {
                loop {
                    let rate = *receiver.borrow_and_update();
                    let Some(ctx) = weak.upgrade() else { return };

                    ctx.notices.update_rate(rate);
                    drop(ctx);
                    if receiver.changed().await.is_err() {
                        return;
                    }
                }
            });
        }
    }

    pub fn push(&self, heading: &str, title: Option<TitleKey>, tone: NoticeTone) {
        self.push_inner(None, heading, title, tone);
    }

    fn restore(ctx: &Rc<Context>) {
        let Ok(profile) = ctx.app.tracking() else {
            return;
        };
        let weak = Rc::downgrade(ctx);

        ctx.spawn(
            async move {
                let notices = profile.pending_availability().unwrap_or_default();
                (profile, notices)
            },
            move |(profile, notices)| {
                let Some(ctx) = weak.upgrade() else { return };

                if !ctx
                    .app
                    .tracking()
                    .is_ok_and(|p| std::sync::Arc::ptr_eq(&p, &profile))
                {
                    return;
                }
                for (id, key, title) in notices {
                    ctx.notices.push_inner(
                        Some((std::sync::Arc::downgrade(&profile), id)),
                        &format!("Now available: {title}"),
                        Some(key),
                        NoticeTone::Success,
                    );
                }
            },
        );
    }

    fn acknowledge(&self, id: Option<i32>) {
        let Some(ctx) = self.context.borrow().upgrade() else {
            return;
        };
        let Ok(profile) = ctx.app.tracking() else {
            return;
        };
        let mut ids = Vec::new();

        for entry in &mut self.history.borrow_mut().entries {
            if id.is_none_or(|id| entry.row.id == id)
                && let Some((owner, n)) = entry.pending.take()
                && owner.ptr_eq(&std::sync::Arc::downgrade(&profile))
            {
                ids.push(n);
            }
        }
        if !ids.is_empty() {
            ctx.spawn(
                async move {
                    let _ = profile.acknowledge_availability(&ids);
                },
                |_| {},
            );
        }
    }

    fn push_inner(
        &self,
        pending: Option<(std::sync::Weak<akaru_app::TrackingProfile>, u64)>,
        heading: &str,
        title: Option<TitleKey>,
        tone: NoticeTone,
    ) {
        if heading.trim().is_empty() || self.suppressed(heading) {
            return;
        }

        let heading = &tidy(heading);
        let notices = self;
        let open = notices
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<NoticeData>().get_open());
        let mut history = notices.history.borrow_mut();

        if history.entries.iter().any(|e| {
            if let Some((_, n)) = &pending {
                return e.pending.as_ref().is_some_and(|(_, id)| id == n);
            }
            e.expires.is_some()
                && e.row.heading.as_str() == heading
                && e.title == title
                && e.row.tone == tone
        }) {
            return;
        }
        history.push(Entry {
            pending,
            row: NoticeRow {
                heading: heading.into(),
                tone,
                link: title.is_some(),
                unread: !open,
                ..Default::default()
            },
            title,
            expires: Some(Instant::now() + TOAST_FOR),
            rate_started: None,
        });
        drop(history);
        if open {
            self.acknowledge(None);
        }
        notices.publish();
    }

    fn suppressed(&self, heading: &str) -> bool {
        heading == "AniList is busy. Try again in a minute."
            && (self
                .rate
                .get()
                .is_some_and(|rate| rate.until > Instant::now())
                || anilist_rate_limit_status()
                    .borrow()
                    .is_some_and(|rate| rate.until > Instant::now()))
    }

    pub(crate) fn update_rate(&self, rate: Option<AniListRateLimit>) {
        let now = Instant::now();
        let rate = rate.filter(|r| r.until > now);

        self.rate.set(rate);
        if let Some(rate) = rate
            && self.last_rate.replace(Some(rate.started)) != Some(rate.started)
        {
            let read = self
                .ui
                .upgrade()
                .is_some_and(|ui| ui.global::<NoticeData>().get_open());

            self.history.borrow_mut().record_rate(rate, now, read);
        }
        self.publish();
    }

    fn publish(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let data = ui.global::<NoticeData>();
        let history = self.history.borrow();
        let unread = history.entries.iter().filter(|e| e.row.unread).count();
        let mut toasts = history
            .entries
            .iter()
            .filter(|e| e.expires.is_some())
            .take(VISIBLE_TOASTS)
            .map(|e| e.row.clone())
            .collect::<Vec<_>>();
        let rows = history
            .entries
            .iter()
            .map(|e| e.row.clone())
            .collect::<Vec<_>>();

        let toast_rows = ModelRc::from(self.toast_rows.clone());
        let history_rows = ModelRc::from(self.history_rows.clone());

        self.slots.borrow_mut().place(&mut toasts);
        sync_rows(&self.toast_rows, &toasts);
        sync_rows(&self.history_rows, &rows);

        data.set_unread(unread as i32);
        if data.get_toasts() != toast_rows {
            data.set_toasts(toast_rows);
        }
        if data.get_history() != history_rows {
            data.set_history(history_rows);
        }

        drop(history);
        self.tick();

        if !self.timer.running() && self.has_work() {
            let weak = self.ui.clone();

            self.timer
                .start(TimerMode::Repeated, Duration::from_millis(250), move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.global::<NoticeData>().invoke_tick();
                    }
                });
        }
    }

    fn has_work(&self) -> bool {
        self.rate.get().is_some()
            || self
                .history
                .borrow()
                .entries
                .iter()
                .any(|e| e.expires.is_some())
    }

    pub fn tick(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let now = Instant::now();
        let data = ui.global::<NoticeData>();
        let expires = self.rate.get().filter(|rate| rate.until > now);

        self.rate.set(expires);
        if let Some(rate) = expires {
            let duration = rate.until - now;
            let seconds = duration.as_secs() + u64::from(duration.subsec_nanos() != 0);
            let countdown = if seconds < 60 {
                format!("Trying again in {seconds}s")
            } else {
                format!("Trying again in {}m {:02}s", seconds / 60, seconds % 60)
            };

            data.set_cooldown(countdown.into());
            data.set_active_id(
                self.history
                    .borrow()
                    .entries
                    .iter()
                    .find(|e| e.rate_started == Some(rate.started))
                    .map_or(0, |e| e.row.id),
            );
        } else {
            data.set_cooldown("".into());
            data.set_active_id(0);
        }
        if self.history.borrow_mut().expire(now) {
            self.publish();
        }
        if !self.has_work() {
            self.timer.stop();
        }
    }

    fn dismiss(&self, id: i32) {
        self.acknowledge(Some(id));
        for entry in &mut self.history.borrow_mut().entries {
            if entry.row.id == id {
                entry.expires = None;
                entry.row.unread = false;
            }
        }
        self.publish();
    }

    fn clear(&self) {
        self.history.borrow_mut().entries.clear();
        self.publish();
    }

    pub fn toggle(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let data = ui.global::<NoticeData>();

        if data.get_open() {
            self.close();
            return;
        }
        data.set_open(true);
        self.acknowledge(None);
        for entry in &mut self.history.borrow_mut().entries {
            entry.row.unread = false;
            entry.expires = None;
        }
        self.publish();
    }

    pub fn close(&self) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<NoticeData>();
        let open = data.get_open();

        data.set_open(false);
        open
    }
}

#[cfg(test)]
mod tests {
    use super::{NoticeRow, ToastSlots, tidy};

    #[test]
    fn notices_read_the_same_way_whatever_the_message_looked_like() {
        assert_eq!(
            tidy("couldn’t reach the server"),
            "Couldn’t reach the server"
        );
        assert_eq!(
            tidy("Couldn’t pause the music."),
            "Couldn’t pause the music"
        );
        assert_eq!(tidy("Loading…"), "Loading…");
        assert_eq!(
            tidy("Couldn’t save this shelf. Try again."),
            "Couldn’t save this shelf. Try again."
        );
        assert_eq!(tidy("Akaru is up to date."), "Akaru is up to date");
    }

    #[test]
    fn surviving_toasts_keep_their_slot_when_a_neighbor_leaves_or_arrives() {
        let mut slots = ToastSlots::default();
        let notice = |id| NoticeRow {
            id,
            ..Default::default()
        };
        let mut initial = [notice(3), notice(2), notice(1)];

        slots.place(&mut initial);

        let mut next = [notice(4), notice(3), notice(1)];

        slots.place(&mut next);

        assert_eq!(next[1].slot, initial[0].slot);
        assert_eq!(next[2].slot, initial[2].slot);
        assert!(initial.iter().all(|row| row.slot != next[0].slot));

        for id in 5..24 {
            let mut rows = [notice(id), notice(id - 1), notice(1)];

            slots.place(&mut rows);

            assert_eq!(rows[2].slot, initial[2].slot);
            assert_ne!(rows[0].slot, rows[1].slot);
            assert_ne!(rows[0].slot, rows[2].slot);
        }
    }
}
