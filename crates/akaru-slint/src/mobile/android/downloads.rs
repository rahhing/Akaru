use std::{
    future::pending,
    sync::{Arc, LazyLock, OnceLock},
    time::Duration,
};

use akaru_app::{App, MobileData, Timestamp};
use jni::{
    Env,
    errors::Error,
    objects::{JClass, JString},
};
use tokio::{
    runtime::Handle,
    sync::{broadcast::error::RecvError, mpsc, watch},
    time::{Instant, sleep_until},
};

use super::{
    APP,
    java::{self, AndroidActivity, DownloadService, Notices, WifiJob as AndroidJob},
    with_activity,
};
use crate::transfers::{Notice, Order, Rest, Situation, Transfers, WifiJob};

const LOOKED_AT: Duration = Duration::from_secs(1);
const IN_THE_DARK: Duration = Duration::from_secs(5);
const UNTIL_THE_LINE_IS_BACK: Duration = Duration::from_secs(60);
const UNTIL_DOWNLOADS_MOVE: Duration = Duration::from_secs(30);
const WHOLE: f32 = 1000.0;
const UNKNOWN: i32 = -1;

const WAITING_FOR_A_CONNECTION: &str = "Waiting for a connection";
const WAITING_FOR_WIFI: &str = "Waiting for Wi-Fi";
const WAITING_TO_TRY_AGAIN: &str = "Waiting to try again";
const CONNECTION_IS_BACK: &str = "The connection is back. Open Akaru to go on";
const WIFI_IS_BACK: &str = "Wi-Fi is back. Open Akaru to go on";
const OPEN_AKARU: &str = "Open Akaru to go on";
const OUT_OF_TIME: &str = "Android allows six hours a day in the background. Open Akaru to go on";

static WISHES: OnceLock<mpsc::UnboundedSender<Wish>> = OnceLock::new();
static SEEN: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(true));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wish {
    Pause,
    Stop,
    GoOn,
    OutOfTime,
    Refused,
    JobBegan,
    JobStopped,
}

impl Wish {
    fn of(number: i32) -> Option<Self> {
        match number {
            0 => Some(Self::Pause),
            1 => Some(Self::Stop),
            2 => Some(Self::GoOn),
            3 => Some(Self::OutOfTime),
            4 => Some(Self::Refused),
            5 => Some(Self::JobBegan),
            6 => Some(Self::JobStopped),
            _ => None,
        }
    }
}

pub fn heard_wish(_env: &mut Env<'_>, _class: JClass<'_>, number: i32) -> Result<(), Error> {
    if let (Some(wishes), Some(wish)) = (WISHES.get(), Wish::of(number)) {
        let _nobody_follows = wishes.send(wish);
    }

    Ok(())
}

pub fn show_seen(seen: bool) {
    SEEN.send_replace(seen);
}

pub fn keep_going(app: &Arc<App>, runtime: &Handle) {
    let (sender, wishes) = mpsc::unbounded_channel();

    if WISHES.set(sender).is_ok() {
        runtime.spawn(follow(app.clone(), wishes));
    }
}

fn transfers(app: &App) -> Transfers {
    let halted = app.is_offline_mode() || app.queue_halt().is_some();

    Transfers::of(app.downloads_engine().list().unwrap_or_default(), halted)
}

async fn follow(app: Arc<App>, mut wishes: mpsc::UnboundedReceiver<Wish>) {
    let mut events = app.subscribe_downloads();
    let mut seen = SEEN.subscribe();
    let mut keeper = Keeper {
        transfers: transfers(&app),
        told: None,
        waits: false,
        line_until: None,
        job: WifiJob::default(),
        moves_until: None,
        has_moved: false,
        told_without_service: None,
        paused: Vec::new(),
        app,
    };

    java::tell(|env, context| {
        AndroidJob::cancel(env, context)?;
        DownloadService::forget(env, context)
    });

    loop {
        let look = Instant::now() + keeper.tell();
        let line_until = keeper.line_until;
        let moves_until = keeper.moves_until;

        tokio::select! {
            event = async {
                sleep_until(look).await;
                events.recv().await
            } => match event {
                Ok(event) => {
                    keeper.transfers.hear(&event);

                    while let Ok(event) = events.try_recv() {
                        keeper.transfers.hear(&event);
                    }
                }
                Err(RecvError::Lagged(_)) => keeper.transfers = transfers(&keeper.app),
                Err(RecvError::Closed) => return,
            },
            () = until(line_until) => keeper.stop_waiting_for_the_line(),
            () = until(moves_until) => {
                if let Some(order) = keeper.job.try_later() {
                    keeper.carry_out(order);
                }
            },
            Some(wish) = wishes.recv() => keeper.obey(wish),
            Ok(()) = seen.changed() => {
                if *seen.borrow_and_update() {
                    keeper.is_back();
                }
            }
        }
    }
}

async fn until(end: Option<Instant>) {
    match end {
        Some(end) => sleep_until(end).await,
        None => pending().await,
    }
}

struct Keeper {
    app: Arc<App>,
    transfers: Transfers,
    told: Option<Notice>,
    waits: bool,
    line_until: Option<Instant>,
    job: WifiJob,
    moves_until: Option<Instant>,
    has_moved: bool,
    told_without_service: Option<Notice>,
    paused: Vec<String>,
}

impl Keeper {
    fn tell(&mut self) -> Duration {
        self.look_after_the_job();

        if self.job.is_asked_for() && !*SEEN.borrow() {
            self.tell_without_service()
        } else {
            self.tell_in_the_service()
        }
    }

    fn rests(&self) -> Option<(&str, Rest)> {
        self.transfers.rests(self.app.mobile_data())
    }

    fn look_after_the_job(&mut self) {
        let now = Situation {
            seen: *SEEN.borrow(),
            served: self.told.is_some(),
            moves: self.transfers.notice().is_some(),
            rests: self.rests().map(|(_, rest)| rest),
            now: Timestamp::now(),
        };

        if let Some(order) = self.job.look_at(now) {
            self.carry_out(order);

            if self.told_without_service.is_some() {
                self.forget();
            }
        }

        self.moves_until = self.job.holds_for_nothing(now).then(|| {
            self.moves_until
                .unwrap_or_else(|| Instant::now() + UNTIL_DOWNLOADS_MOVE)
        });
    }

    fn tell_without_service(&mut self) -> Duration {
        let moving = self.transfers.notice();
        let moves = moving.is_some();

        self.has_moved |= moves;

        let waiting = || {
            let (title, rest) = self.rests().filter(|_| self.has_moved)?;

            Some(Notice {
                title: title.to_owned(),
                detail: words_of(rest).to_owned(),
                others: 0,
                progress: None,
            })
        };

        let Some(notice) = moving.or_else(waiting) else {
            return Duration::ZERO;
        };
        let already_there = self.told_without_service.as_ref();

        if already_there == Some(&notice) {
            return Duration::ZERO;
        }

        let says_the_same = moves
            && already_there.is_some_and(|told| {
                !says_what_is_waited_for(told) && told.is_about_the_same(&notice)
            });

        if says_the_same && !is_screen_on() {
            return IN_THE_DARK;
        }

        java::tell(|env, context| {
            let title = JString::new(env, &notice.title)?;
            let detail = JString::new(env, notice.line())?;

            DownloadService::tell_without_service(
                env,
                context,
                &title,
                &detail,
                moves,
                thousandths(&notice),
            )
        });
        self.told_without_service = Some(notice);

        LOOKED_AT
    }

    fn tell_in_the_service(&mut self) -> Duration {
        let goes_on = !self.waits && (self.told.is_some() || self.transfers.has_begun());
        let notice = self.transfers.notice().filter(|_| goes_on);

        if notice.is_none() && self.told.is_some() {
            match self.rests().map(|(_, rest)| rest) {
                Some(later @ Rest::Until(_)) => {
                    self.leave_until(later);
                    return self.tell();
                }
                Some(for_the_line) => {
                    self.wait_for_the_line(for_the_line);
                    return Duration::ZERO;
                }
                None => {}
            }
        }

        let waited = self.line_until.take().is_some();

        if notice == self.told {
            return Duration::ZERO;
        }

        let Some(notice) = notice else {
            self.told = None;
            java::tell(|env, _| DownloadService::leave(env));
            return Duration::ZERO;
        };
        let already_there = self.told.as_ref();

        let says_the_same =
            !waited && already_there.is_some_and(|told| told.is_about_the_same(&notice));

        if says_the_same && !is_screen_on() {
            return IN_THE_DARK;
        }
        if already_there.is_none() && *SEEN.borrow() {
            ask_to_show_notices();
        }

        stay(&notice);
        self.told = Some(notice);

        LOOKED_AT
    }

    fn wait_for_the_line(&mut self, rest: Rest) {
        let words = words_of(rest);
        let is_said = |told: &Notice| self.line_until.is_some() && told.detail == words;

        let Some(told) = self.told.as_mut().filter(|told| !is_said(told)) else {
            return;
        };

        told.detail = words.to_owned();
        told.others = 0;
        stay(told);

        self.line_until
            .get_or_insert_with(|| Instant::now() + UNTIL_THE_LINE_IS_BACK);
    }

    fn stop_waiting_for_the_line(&mut self) {
        self.line_until = None;

        if let Some((_, rest)) = self.rests() {
            self.leave_until(rest);
        }
    }

    fn leave_until(&mut self, rest: Rest) {
        self.line_until = None;
        self.told = None;
        self.has_moved = true;
        java::tell(|env, _| DownloadService::leave(env));

        let order = self.job.schedule(rest);

        self.carry_out(order);
    }

    fn carry_out(&self, order: Order) {
        let (rest, holds_a_job) = match order {
            Order::Schedule(rest) => (rest, false),
            Order::Reschedule(rest) => (rest, true),
            Order::Cancel => {
                java::tell(|env, context| AndroidJob::cancel(env, context));
                return;
            }
            Order::Finish { again } => {
                java::tell(|env, _| AndroidJob::finish(env, again));
                return;
            }
        };
        let on_any_network = self.app.mobile_data() == MobileData::Allowed;

        let (wait, any_network, without_akaru) = match rest {
            Rest::UntilOnline => (0, on_any_network, CONNECTION_IS_BACK),
            Rest::UntilWifi => (0, false, WIFI_IS_BACK),
            Rest::Until(at) => (
                at.unix_millis()
                    .saturating_sub(Timestamp::now().unix_millis()),
                on_any_network,
                OPEN_AKARU,
            ),
        };

        java::tell(|env, context| {
            let without_akaru = JString::new(env, without_akaru)?;

            if holds_a_job {
                AndroidJob::finish(env, false)?;
            }

            AndroidJob::schedule(env, context, wait, any_network, &without_akaru)
        });
    }

    fn try_what_is_due(&self) {
        if let Err(error) = self.app.set_mobile_data(self.app.mobile_data()) {
            eprintln!("akaru-slint: {error}");
        }
    }

    fn is_back(&mut self) {
        self.has_moved = false;

        if std::mem::take(&mut self.waits) || self.told_without_service.is_some() {
            self.forget();
        }
    }

    fn forget(&mut self) {
        self.told_without_service = None;
        java::tell(|env, context| DownloadService::forget(env, context));
    }

    fn obey(&mut self, wish: Wish) {
        match wish {
            Wish::Pause => {
                self.rest("Paused", OPEN_AKARU);
                self.pause_all();
            }
            Wish::Stop => {
                self.pause_all();
                self.paused.clear();
            }
            Wish::GoOn => {
                for key in std::mem::take(&mut self.paused) {
                    if let Err(error) = self.app.resume_download(&key) {
                        eprintln!("akaru-slint: {error}");
                    }
                }

                self.transfers = transfers(&self.app);
                self.told = None;
                self.waits = false;

                if self.transfers.notice().is_none() {
                    java::tell(|env, _| DownloadService::leave(env));
                }
            }
            Wish::OutOfTime => {
                self.waits = true;
                self.rest(OUT_OF_TIME, "");
            }
            Wish::Refused => {
                self.waits = true;
                self.told = None;
            }
            Wish::JobBegan => {
                self.job.began();
                self.try_what_is_due();
            }
            Wish::JobStopped => self.job.was_stopped(),
        }
    }

    fn pause_all(&mut self) {
        self.paused = self.transfers.keys();

        for key in &self.paused {
            if let Err(error) = self.app.pause_download(key) {
                eprintln!("akaru-slint: {error}");
            }
        }

        self.transfers = transfers(&self.app);
    }

    fn rest(&mut self, detail: &str, without_akaru: &str) {
        let Some(told) = self
            .told
            .take()
            .or_else(|| self.told_without_service.take())
        else {
            return;
        };

        java::tell(|env, context| {
            let title = JString::new(env, &told.title)?;
            let detail = JString::new(env, detail)?;
            let without_akaru = JString::new(env, without_akaru)?;

            DownloadService::rest(env, context, &title, &detail, &without_akaru)
        });
    }
}

fn words_of(rest: Rest) -> &'static str {
    match rest {
        Rest::UntilOnline => WAITING_FOR_A_CONNECTION,
        Rest::UntilWifi => WAITING_FOR_WIFI,
        Rest::Until(_) => WAITING_TO_TRY_AGAIN,
    }
}

fn says_what_is_waited_for(notice: &Notice) -> bool {
    [
        WAITING_FOR_A_CONNECTION,
        WAITING_FOR_WIFI,
        WAITING_TO_TRY_AGAIN,
    ]
    .contains(&notice.detail.as_str())
}

fn thousandths(notice: &Notice) -> i32 {
    notice
        .progress
        .map_or(UNKNOWN, |progress| (progress * WHOLE) as i32)
}

fn stay(notice: &Notice) {
    java::tell(|env, context| {
        let title = JString::new(env, &notice.title)?;
        let detail = JString::new(env, notice.line())?;

        DownloadService::stay(env, context, &title, &detail, thousandths(notice))
    });
}

fn is_screen_on() -> bool {
    java::call(|env, context| DownloadService::is_screen_on(env, context)).unwrap_or(true)
}

fn ask_to_show_notices() {
    let Some(app) = APP.get() else {
        return;
    };

    let asked = with_activity(app, |env, activity| {
        let activity = env.new_local_ref(activity)?;
        let activity = AndroidActivity::cast_local(env, activity)?;

        Notices::ask_once(env, &activity)
    });

    if let Err(error) = asked {
        eprintln!("akaru-slint: notifications could not be asked for: {error}");
    }
}
