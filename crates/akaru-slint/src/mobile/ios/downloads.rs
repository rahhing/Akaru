use std::{
    cell::Cell,
    ptr::NonNull,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_app::{App, DownloadEvent};
use block2::RcBlock;
use objc2::{AnyThread, MainThreadMarker, Message, available, rc::Retained};
use objc2_background_tasks::{
    BGContinuedProcessingTask, BGContinuedProcessingTaskRequest, BGTask, BGTaskScheduler,
};
use objc2_foundation::{NSBundle, NSProgressReporting, NSString, ns_string};
use objc2_ui_kit::{UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid};
use tokio::{
    runtime::Handle,
    sync::{
        broadcast::error::RecvError,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        watch,
    },
    time::{Instant, sleep_until},
};

use crate::transfers::{Batch, Notice, Transfers};

const LOOKED_AT: Duration = Duration::from_secs(1);
const WHOLE: f32 = 100_000.0;

static SEEN: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(true));
static CARRIED: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(false));
static WANTED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HALF_A_MINUTE: Cell<Option<UIBackgroundTaskIdentifier>> = const { Cell::new(None) };
}

struct Shown(Retained<BGContinuedProcessingTask>);

unsafe impl Send for Shown {}

enum Word {
    Begun(Shown),
    Ended,
}

pub fn downloads_carried() -> watch::Receiver<bool> {
    CARRIED.subscribe()
}

pub fn show_seen(seen: bool) {
    SEEN.send_replace(seen);

    if seen {
        give_time_back();
    } else if WANTED.load(Ordering::Relaxed) && !*CARRIED.borrow() {
        take_half_a_minute();
    }
}

pub fn keep_downloads_going(app: &Arc<App>, runtime: &Handle) {
    let (tell, words) = unbounded_channel();

    runtime.spawn(follow(app.clone(), Carrier::new(tell), words));
}

async fn follow(app: Arc<App>, mut carrier: Carrier, mut words: UnboundedReceiver<Word>) {
    let mut events = app.subscribe_downloads();
    let mut seen = SEEN.subscribe();
    let mut work = Work::default();

    work.look_at(&app);

    loop {
        let look = Instant::now() + carrier.follow(work.notice().as_ref(), work.batch.progress());

        tokio::select! {
            event = async {
                sleep_until(look).await;
                events.recv().await
            } => match event {
                Ok(event) => {
                    work.hear(&event);

                    while let Ok(event) = events.try_recv() {
                        work.hear(&event);
                    }
                }
                Err(RecvError::Lagged(_)) => work.look_at(&app),
                Err(RecvError::Closed) => return,
            },
            Some(word) = words.recv() => carrier.hear(word),
            Ok(()) = seen.changed() => {
                if *seen.borrow_and_update() {
                    carrier.may_ask_again();
                }
            }
        }
    }
}

#[derive(Default)]
struct Work {
    transfers: Transfers,
    batch: Batch,
}

impl Work {
    fn look_at(&mut self, app: &App) {
        let halted = app.is_offline_mode() || app.queue_halt().is_some();
        let jobs = app.downloads_engine().list().unwrap_or_default();

        self.batch.look_at(&jobs);
        self.transfers = Transfers::of(jobs, halted);
    }

    fn hear(&mut self, event: &DownloadEvent) {
        self.batch.hear(event);
        self.transfers.hear(event);
    }

    fn notice(&mut self) -> Option<Notice> {
        let notice = self.transfers.notice();

        if notice.is_none() {
            self.batch = Batch::default();
        }

        notice
    }
}

struct Carrier {
    name: Option<String>,
    task: Option<Shown>,
    is_asked: bool,
}

impl Carrier {
    fn new(tell: UnboundedSender<Word>) -> Self {
        Self {
            name: register(tell),
            task: None,
            is_asked: false,
        }
    }

    fn follow(&mut self, notice: Option<&Notice>, progress: f32) -> Duration {
        let was_wanted = WANTED.swap(notice.is_some(), Ordering::Relaxed);

        let Some(notice) = notice else {
            if was_wanted {
                self.finish();
            }

            return Duration::ZERO;
        };

        if let Some(task) = &self.task {
            task.tell(notice, progress);

            return LOOKED_AT;
        }
        if !self.is_asked
            && *SEEN.borrow()
            && let Some(name) = &self.name
        {
            self.is_asked = true;
            ask(name, notice);
        }

        Duration::ZERO
    }

    fn hear(&mut self, word: Word) {
        match word {
            Word::Begun(task) if WANTED.load(Ordering::Relaxed) => {
                self.task = Some(task);
                CARRIED.send_replace(true);
                no_longer_borrow_time();
            }
            Word::Begun(task) => task.end(true),
            Word::Ended => {
                if let Some(task) = self.task.take() {
                    task.end(false);
                }

                CARRIED.send_replace(false);
            }
        }
    }

    fn may_ask_again(&mut self) {
        self.is_asked = self.task.is_some();
    }

    fn finish(&mut self) {
        if let Some(task) = self.task.take() {
            task.end(true);
        } else if self.is_asked
            && let Some(name) = &self.name
        {
            unsafe {
                BGTaskScheduler::sharedScheduler()
                    .cancelTaskRequestWithIdentifier(&NSString::from_str(name));
            }
        }

        self.is_asked = false;
        CARRIED.send_replace(false);
        no_longer_borrow_time();
    }
}

impl Shown {
    fn tell(&self, notice: &Notice, progress: f32) {
        let whole = self.0.progress();

        whole.setTotalUnitCount(WHOLE as i64);
        whole.setCompletedUnitCount((progress * WHOLE) as i64);

        unsafe {
            self.0.updateTitle_subtitle(
                &NSString::from_str(&notice.title),
                &NSString::from_str(&notice.line()),
            );
        }
    }

    fn end(self, whole: bool) {
        unsafe { self.0.setTaskCompletedWithSuccess(whole) };
    }
}

fn register(tell: UnboundedSender<Word>) -> Option<String> {
    if !available!(ios = 26.0) {
        return None;
    }

    let name = format!("{}.downloads", NSBundle::mainBundle().bundleIdentifier()?);
    let begin = RcBlock::new(move |task: NonNull<BGTask>| {
        let task = unsafe { task.as_ref() };
        let Some(task) = task.downcast_ref::<BGContinuedProcessingTask>() else {
            unsafe { task.setTaskCompletedWithSuccess(false) };
            return;
        };
        let end = RcBlock::new({
            let tell = tell.clone();

            move || {
                let _heard = tell.send(Word::Ended);
            }
        });

        unsafe { task.setExpirationHandler(Some(&end)) };

        let _heard = tell.send(Word::Begun(Shown(task.retain())));
    });

    let is_allowed = unsafe {
        BGTaskScheduler::sharedScheduler().registerForTaskWithIdentifier_usingQueue_launchHandler(
            &NSString::from_str(&name),
            None,
            &begin,
        )
    };

    is_allowed.then_some(name)
}

fn ask(name: &str, notice: &Notice) {
    let request = unsafe {
        BGContinuedProcessingTaskRequest::initWithIdentifier_title_subtitle(
            BGContinuedProcessingTaskRequest::alloc(),
            &NSString::from_str(name),
            &NSString::from_str(&notice.title),
            &NSString::from_str(&notice.line()),
        )
    };

    if let Err(error) =
        unsafe { BGTaskScheduler::sharedScheduler().submitTaskRequest_error(&request) }
    {
        eprintln!("akaru-slint: downloads stop when Akaru is left: {error}");
    }
}

fn take_half_a_minute() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let over = RcBlock::new(give_time_back);

    give_time_back();

    let time = UIApplication::sharedApplication(main)
        .beginBackgroundTaskWithName_expirationHandler(Some(ns_string!("Downloads")), Some(&over));

    HALF_A_MINUTE.set((time != unsafe { UIBackgroundTaskInvalid }).then_some(time));
}

fn give_time_back() {
    if let Some(main) = MainThreadMarker::new()
        && let Some(time) = HALF_A_MINUTE.take()
    {
        UIApplication::sharedApplication(main).endBackgroundTask(time);
    }
}

fn no_longer_borrow_time() {
    let _gone = slint::invoke_from_event_loop(give_time_back);
}
