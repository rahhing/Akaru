use std::{
    future::pending,
    sync::{Arc, LazyLock, OnceLock},
    time::Duration,
};

use akaru_app::App;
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
    java::{self, AndroidActivity, DownloadService, Notices},
    with_activity,
};
use crate::transfers::{Notice, Transfers};

const LOOKED_AT: Duration = Duration::from_secs(1);
const IN_THE_DARK: Duration = Duration::from_secs(5);
const UNTIL_WIFI_IS_BACK: Duration = Duration::from_secs(60);
const WHOLE: f32 = 1000.0;
const UNKNOWN: i32 = -1;

const WAITING_FOR_WIFI: &str = "Waiting for Wi-Fi";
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
}

impl Wish {
    fn of(number: i32) -> Option<Self> {
        match number {
            0 => Some(Self::Pause),
            1 => Some(Self::Stop),
            2 => Some(Self::GoOn),
            3 => Some(Self::OutOfTime),
            4 => Some(Self::Refused),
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
        wifi_until: None,
        paused: Vec::new(),
        app,
    };

    loop {
        let look = Instant::now() + keeper.tell();
        let wifi_until = keeper.wifi_until;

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
            () = async {
                match wifi_until {
                    Some(end) => sleep_until(end).await,
                    None => pending().await,
                }
            } => keeper.give_up_on_wifi(),
            Some(wish) = wishes.recv() => keeper.obey(wish),
            Ok(()) = seen.changed() => {
                if *seen.borrow_and_update() && std::mem::take(&mut keeper.waits) {
                    java::tell(|env, context| DownloadService::forget(env, context));
                }
            }
        }
    }
}

struct Keeper {
    app: Arc<App>,
    transfers: Transfers,
    told: Option<Notice>,
    waits: bool,
    wifi_until: Option<Instant>,
    paused: Vec<String>,
}

impl Keeper {
    fn tell(&mut self) -> Duration {
        let goes_on = !self.waits && (self.told.is_some() || self.transfers.has_begun());
        let notice = self.transfers.notice().filter(|_| goes_on);

        if notice.is_none() && self.told.is_some() && self.transfers.waits_for_wifi() {
            self.wait_for_wifi();
            return Duration::ZERO;
        }

        let waited = self.wifi_until.take().is_some();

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

    fn wait_for_wifi(&mut self) {
        let Some(told) = self.told.as_mut().filter(|_| self.wifi_until.is_none()) else {
            return;
        };

        told.detail = WAITING_FOR_WIFI.to_owned();
        told.others = 0;
        stay(told);

        self.wifi_until = Some(Instant::now() + UNTIL_WIFI_IS_BACK);
    }

    fn give_up_on_wifi(&mut self) {
        self.wifi_until = None;

        if *SEEN.borrow() {
            self.told = None;
            java::tell(|env, _| DownloadService::leave(env));
        } else {
            self.waits = true;
            self.rest(WAITING_FOR_WIFI, "");
        }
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
        let Some(told) = self.told.take() else {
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

fn stay(notice: &Notice) {
    let progress = notice
        .progress
        .map_or(UNKNOWN, |progress| (progress * WHOLE) as i32);

    java::tell(|env, context| {
        let title = JString::new(env, &notice.title)?;
        let detail = JString::new(env, notice.line())?;

        DownloadService::stay(env, context, &title, &detail, progress)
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
