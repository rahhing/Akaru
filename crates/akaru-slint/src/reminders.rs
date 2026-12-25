use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{DomainEvent, EpisodeReminders, Reminder, Timestamp};
use jiff::ZonedDateTime;
use slint::{ComponentHandle, Timer, TimerMode};
use tokio::{
    sync::{broadcast::error::RecvError, mpsc::UnboundedReceiver, oneshot},
    task::AbortHandle,
};

use crate::{
    AppWindow, ReminderData,
    navigation::Page,
    pages::{Context, schedule::coming_days},
};

pub const KEPT_BY_AN_IPHONE: usize = 60;
pub const REST_BEFORE_PLANNING: Duration = Duration::from_secs(15);
const REFUSED: &str = "Allow notifications for Akaru in the settings of this device";
const PROMISED: &str = "Akaru tells you when an episode is out";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    #[default]
    Unasked,
    Granted,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Impossible,
    Off,
    On,
    Refused,
}

pub trait System {
    fn permission(&self) -> oneshot::Receiver<Permission>;

    fn ask(&self) -> oneshot::Receiver<Permission>;

    fn replace_all(&self, reminders: &[Reminder]);

    fn opened(&self) -> Option<UnboundedReceiver<String>>;

    fn open_settings(&self);
}

#[derive(Default)]
pub struct Reminders {
    system: OnceCell<Box<dyn System>>,
    permission: Cell<Permission>,
    planned: RefCell<Option<Vec<Reminder>>>,
    planning: RefCell<Option<AbortHandle>>,
    rest: Timer,
}

impl Reminders {
    pub fn standing(&self, ctx: &Context) -> Standing {
        if self.system.get().is_none() {
            return Standing::Impossible;
        }

        match (ctx.app.episode_reminders(), self.permission.get()) {
            (Ok(EpisodeReminders::On), Permission::Refused) => Standing::Refused,
            (Ok(EpisodeReminders::On), _) => Standing::On,
            _ => Standing::Off,
        }
    }

    pub fn open_settings(&self) {
        if let Some(system) = self.system.get() {
            system.open_settings();
        }
    }

    fn hand_over(&self, reminders: Vec<Reminder>) {
        if self.planned.borrow().as_ref() == Some(&reminders) {
            return;
        }
        if let Some(system) = self.system.get() {
            system.replace_all(&reminders);
        }

        self.planned.replace(Some(reminders));
    }

    fn stop_planning(&self) {
        if let Some(planning) = self.planning.borrow_mut().take() {
            planning.abort();
        }
    }
}

pub fn bind(ctx: &Rc<Context>, ui: &AppWindow, system: Option<Box<dyn System>>) {
    let Some(system) = system else {
        return;
    };
    let opened = system.opened();

    if ctx.reminders.system.set(system).is_err() {
        return;
    }

    follow_answers(ctx, ui);
    follow_changes(ctx);
    if let Some(opened) = opened {
        follow_taps(ctx, opened);
    }
    read_permission(ctx);
    plan_soon(ctx);
}

fn follow_answers(ctx: &Rc<Context>, ui: &AppWindow) {
    let data = ui.global::<ReminderData>();
    let weak = Rc::downgrade(ctx);

    data.on_answer(move |wanted| {
        if let Some(ctx) = weak.upgrade() {
            if let Some(ui) = ctx.ui.upgrade() {
                ui.global::<ReminderData>().set_offered(false);
            }

            choose(&ctx, wanted);
        }
    });

    let weak = Rc::downgrade(ctx);

    data.on_seen(move || {
        if let Some(ctx) = weak.upgrade() {
            read_permission(&ctx);
            plan_soon(&ctx);
        }
    });
}

fn follow_changes(ctx: &Rc<Context>) {
    let mut events = ctx.app.subscribe_events();
    let weak = Rc::downgrade(ctx);

    let _listener = slint::spawn_local(async move {
        loop {
            let matters = match events.recv().await {
                Ok(event) => matches!(
                    event,
                    DomainEvent::ProfileSwitched { .. }
                        | DomainEvent::SettingsChanged { .. }
                        | DomainEvent::WatchStateChanged { .. }
                        | DomainEvent::LibraryChanged { .. }
                ),
                Err(RecvError::Lagged(_)) => true,
                Err(RecvError::Closed) => return,
            };
            let Some(ctx) = weak.upgrade() else {
                return;
            };

            if matters {
                plan_soon(&ctx);
            }
        }
    });
}

fn follow_taps(ctx: &Rc<Context>, mut opened: UnboundedReceiver<String>) {
    let weak = Rc::downgrade(ctx);

    let _listener = slint::spawn_local(async move {
        while let Some(link) = opened.recv().await {
            let Some(ctx) = weak.upgrade() else {
                return;
            };

            if ctx.app.active_profile().is_none() {
                ctx.toast("Choose a profile first, then tap the notification again.");
                continue;
            }
            if let Some(title) = Reminder::title(&link) {
                ctx.open(Page::Title(title));
            }
        }
    });
}

fn read_permission(ctx: &Rc<Context>) {
    let Some(system) = ctx.reminders.system.get() else {
        return;
    };
    let answer = system.permission();
    let weak = Rc::downgrade(ctx);

    let _waiting = slint::spawn_local(async move {
        let (Ok(permission), Some(ctx)) = (answer.await, weak.upgrade()) else {
            return;
        };

        keep_permission(&ctx, permission);
        if permission == Permission::Unasked && ctx.reminders.standing(&ctx) == Standing::On {
            ask(&ctx);
        }
    });
}

fn keep_permission(ctx: &Rc<Context>, permission: Permission) {
    let before = ctx.reminders.permission.replace(permission);

    if before != permission {
        tell_settings(ctx);
        plan_soon(ctx);
    }
}

fn tell_settings(ctx: &Context) {
    if let Some(ui) = ctx.ui.upgrade() {
        ui.global::<ReminderData>().invoke_changed();
    }
}

pub fn offer_once(ctx: &Rc<Context>) {
    let reminders = &ctx.reminders;
    let is_new = reminders.system.get().is_some()
        && matches!(ctx.app.episode_reminders(), Ok(EpisodeReminders::Unasked));

    if is_new && let Some(ui) = ctx.ui.upgrade() {
        ui.global::<ReminderData>().set_offered(true);
        save(ctx, EpisodeReminders::Off, |_| {});
    }
}

pub fn choose(ctx: &Rc<Context>, on: bool) {
    if on {
        save(ctx, EpisodeReminders::On, ask);
    } else {
        save(ctx, EpisodeReminders::Off, plan);
    }
}

fn save(ctx: &Rc<Context>, choice: EpisodeReminders, then: impl FnOnce(&Rc<Context>) + 'static) {
    let Some(profile) = ctx.app.active_profile() else {
        return;
    };
    let app = ctx.app.clone();
    let weak = Rc::downgrade(ctx);

    ctx.spawn(
        async move { app.set_episode_reminders(profile.id, choice).await },
        move |saved| {
            let Some(ctx) = weak.upgrade() else {
                return;
            };

            tell_settings(&ctx);
            match saved {
                Ok(()) => then(&ctx),
                Err(error) => ctx.toast(&crate::text::explain(&error)),
            }
        },
    );
}

fn ask(ctx: &Rc<Context>) {
    let Some(system) = ctx.reminders.system.get() else {
        return;
    };
    let answer = system.ask();
    let weak = Rc::downgrade(ctx);

    let _waiting = slint::spawn_local(async move {
        let (Ok(permission), Some(ctx)) = (answer.await, weak.upgrade()) else {
            return;
        };

        keep_permission(&ctx, permission);
        if permission == Permission::Granted {
            ctx.toast_success(PROMISED);
            plan(&ctx);
        } else {
            ctx.toast(REFUSED);
        }
    });
}

fn plan_soon(ctx: &Rc<Context>) {
    let weak = Rc::downgrade(ctx);

    ctx.reminders
        .rest
        .start(TimerMode::SingleShot, REST_BEFORE_PLANNING, move || {
            if let Some(ctx) = weak.upgrade() {
                plan(&ctx);
            }
        });
}

fn plan(ctx: &Rc<Context>) {
    let reminders = &ctx.reminders;

    reminders.rest.stop();
    reminders.stop_planning();

    let Some(profile) = ctx.app.active_profile() else {
        return;
    };

    match reminders.standing(ctx) {
        Standing::Impossible | Standing::Refused => return,
        Standing::Off => {
            reminders.hand_over(Vec::new());
            return;
        }
        Standing::On => {}
    }

    let now = ZonedDateTime::now();
    let range = coming_days(&now);
    let now = Timestamp::from_unix_millis(now.timestamp().as_millisecond());

    let app = ctx.app.clone();
    let weak = Rc::downgrade(ctx);

    let planning = ctx.spawn(
        async move { app.next_reminders(range, now, KEPT_BY_AN_IPHONE).await },
        move |next| {
            let (Some(next), Some(ctx)) = (next, weak.upgrade()) else {
                return;
            };
            let is_still_theirs = ctx
                .app
                .active_profile()
                .is_some_and(|active| active.id == profile.id);

            if is_still_theirs {
                ctx.reminders.hand_over(next);
            }
        },
    );

    reminders.planning.replace(Some(planning));
}

#[cfg(test)]
pub mod pretended {
    use std::{cell::RefCell, rc::Rc};

    use akaru_app::Reminder;
    use tokio::sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        oneshot,
    };

    use super::{Permission, System};

    #[derive(Default)]
    pub struct Seen {
        pub permission: Permission,
        pub answer: Permission,
        pub asked: usize,
        pub plans: Vec<Vec<Reminder>>,
        pub settings_opened: usize,
    }

    pub struct Phone {
        pub seen: Rc<RefCell<Seen>>,
        taps: RefCell<Option<UnboundedReceiver<String>>>,
    }

    impl Phone {
        pub fn new(answer: Permission) -> (Self, Rc<RefCell<Seen>>, UnboundedSender<String>) {
            let (tap, taps) = unbounded_channel();
            let seen = Rc::new(RefCell::new(Seen {
                answer,
                ..Seen::default()
            }));

            (
                Self {
                    seen: seen.clone(),
                    taps: RefCell::new(Some(taps)),
                },
                seen,
                tap,
            )
        }
    }

    fn answered(permission: Permission) -> oneshot::Receiver<Permission> {
        let (answer, answered) = oneshot::channel();
        let _heard = answer.send(permission);

        answered
    }

    impl System for Phone {
        fn permission(&self) -> oneshot::Receiver<Permission> {
            answered(self.seen.borrow().permission)
        }

        fn ask(&self) -> oneshot::Receiver<Permission> {
            let mut seen = self.seen.borrow_mut();

            seen.asked += 1;
            if seen.permission == Permission::Unasked {
                seen.permission = seen.answer;
            }

            answered(seen.permission)
        }

        fn replace_all(&self, reminders: &[Reminder]) {
            self.seen.borrow_mut().plans.push(reminders.to_vec());
        }

        fn opened(&self) -> Option<UnboundedReceiver<String>> {
            self.taps.borrow_mut().take()
        }

        fn open_settings(&self) {
            self.seen.borrow_mut().settings_opened += 1;
        }
    }
}
