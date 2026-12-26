use std::{
    net::Ipv4Addr,
    ops::Deref,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use akaru_app::{App, Device, MemorySecretStore, StartConfig, StartupOptions};
use akaru_stage::{Heard, Service, Setting, Stage};
use i_slint_core::{
    items::TextInput,
    lengths::{LogicalPoint, LogicalRect},
    platform::WindowEvent,
};
use slint::{ComponentHandle, PhysicalSize};
use tempfile::TempDir;

use super::{
    super::{
        super::super::setup, access::field_label, session::in_its_own_process_without_network,
    },
    LAID_TABLET, PHONE, TABLET, TURNED, Walk, every_item, label, placed, step,
};
use crate::{
    Form, Motion, Options, PageKind, bind_session, navigation::Page, prepare_profile,
    router::Video, ui_runtime,
};

#[path = "touch_ask.rs"]
mod ask;
#[path = "touch_begin.rs"]
mod begin;
#[path = "touch_browse.rs"]
mod browse;
#[path = "touch_extend.rs"]
mod extend;
#[path = "touch_find.rs"]
mod find;
#[path = "touch_float.rs"]
mod float;
#[path = "touch_guard.rs"]
mod guard;
#[path = "touch_hear.rs"]
mod hear;
#[path = "touch_host.rs"]
mod host;
#[path = "touch_links.rs"]
mod links;
#[path = "touch_listen.rs"]
mod listen;
#[path = "touch_manga.rs"]
mod manga;
#[path = "touch_mark.rs"]
mod mark;
#[path = "touch_online.rs"]
mod online;
#[path = "touch_own.rs"]
mod own;
#[path = "touch_pair.rs"]
mod pair;
#[path = "touch_plex.rs"]
mod plex;
#[path = "touch_remind.rs"]
mod remind;
#[path = "touch_rest.rs"]
mod rest;
#[path = "touch_save.rs"]
mod save;
#[path = "touch_speak.rs"]
mod speak;
#[path = "touch_stream.rs"]
mod stream;
#[path = "touch_track.rs"]
mod track;
#[path = "touch_tune.rs"]
mod tune;
#[path = "touch_visit.rs"]
mod visit;
#[path = "touch_watch.rs"]
mod watch;

const FRAME: Duration = Duration::from_millis(16);
const REAL_PAUSE: Duration = Duration::from_millis(12);
const PATIENCE: Duration = Duration::from_secs(25);
const PRESS: Duration = Duration::from_millis(60);
const ANSWER: Duration = Duration::from_millis(400);
const MOVEMENT: Duration = Duration::from_millis(1200);
const SHORT_MOVEMENT: Duration = Duration::from_millis(600);

fn runs_alone(module: &str, test: &str) -> bool {
    in_its_own_process_without_network(&format!("{}::live::{module}::{test}", super::MODULE))
}

async fn start_app(folder: &Path) -> App {
    let documents = folder.join("Documents");
    let app = App::start_with(
        StartConfig {
            database_path: folder.join("accounts.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        StartupOptions {
            online_metadata: true,
            device: Device::handheld(),
            ..StartupOptions::default()
        },
    )
    .await
    .unwrap();

    prepare_profile(&app).await.unwrap();
    std::fs::create_dir(&documents).unwrap();
    app.add_library_root(documents).await.unwrap();

    app
}

struct Live {
    walk: Walk,
    app: Arc<App>,
    stage: Stage,
    folder: TempDir,
}

impl Deref for Live {
    type Target = Walk;

    fn deref(&self) -> &Walk {
        &self.walk
    }
}

impl Live {
    fn new(size: PhysicalSize) -> Self {
        let live = Self::untouched(size);

        live.session
            .runtime
            .block_on(live.app.finish_profile_setup())
            .unwrap();

        live
    }

    fn untouched(size: PhysicalSize) -> Self {
        let runtime = ui_runtime().unwrap();
        let folder = tempfile::tempdir().unwrap();

        let stage = runtime
            .block_on(Stage::open(
                (Ipv4Addr::LOCALHOST, 0).into(),
                Setting {
                    props: &folder.path().join("props"),
                    voices: None,
                    film_seconds: 40,
                },
            ))
            .unwrap();

        akaru_net::send_everything_to(stage.base().clone()).unwrap();

        let app = Arc::new(runtime.block_on(start_app(folder.path())));
        let mut options = Options::parse(
            [
                "--size".to_owned(),
                format!("{}x{}", size.width, size.height),
            ]
            .into_iter(),
        )
        .unwrap();

        options.touch = true;

        let (pump, ui) = setup(&options).unwrap();
        let session =
            bind_session(&ui, &options, Video::Headless, runtime, app.clone(), None).unwrap();

        ui.global::<Motion>().set_live(true);

        Self {
            walk: Walk::of(pump, ui, session, size),
            app,
            stage,
            folder,
        }
    }

    fn turn(&mut self, size: PhysicalSize) {
        self.walk.turn(size);
        self.wait(MOVEMENT);
    }

    fn lay_or_raise(&mut self) {
        let PhysicalSize { width, height } = self.walk.size;

        self.turn(PhysicalSize {
            width: height,
            height: width,
        });
    }

    fn told(&self, service: Service, path: &str) -> Vec<Heard> {
        self.stage
            .heard(service)
            .into_iter()
            .filter(|heard| heard.path == path && heard.method != "GET")
            .collect()
    }

    fn unanswered(&self) -> Vec<Heard> {
        self.stage
            .heard_by_anyone()
            .into_iter()
            .filter(|heard| !heard.known)
            .collect()
    }

    fn was_understood_by(&self, service: Service) {
        let misunderstood = self.stage.misunderstood(service);

        assert!(misunderstood.is_empty(), "{misunderstood:#?}");
    }

    fn start(&self, page: Page, kind: PageKind) {
        self.session.router.start(page);
        self.until("the first page", || self.ui.get_page() == kind);
        self.rest();
    }

    fn until(&self, what: &str, ready: impl Fn() -> bool) {
        let started = Instant::now();

        while !ready() {
            if started.elapsed() > PATIENCE {
                self.take("stuck", &what.replace(' ', "-"));
                panic!(
                    "waited for {what} among {:?}, and nobody answered {:#?}",
                    self.offered(),
                    self.unanswered(),
                );
            }
            step(&self.pump, FRAME);
            thread::sleep(REAL_PAUSE);
        }
    }

    fn rest(&self) {
        self.live(ANSWER);
        self.until("the pictures", || {
            !self.session.router.loading() && self.session.artwork.pending() == 0
        });
        self.wait(MOVEMENT);
    }

    fn live(&self, length: Duration) {
        let started = Instant::now();

        while started.elapsed() < length {
            step(&self.pump, FRAME);
            thread::sleep(REAL_PAUSE);
        }
    }

    fn press(&self, at: LogicalPoint) {
        self.hold(at, PRESS);
        self.wait(PRESS);
    }

    fn press_named(&self, name: &str) {
        self.until(name, || self.named(name).is_some());
        self.wait(SHORT_MOVEMENT);
        self.press(self.named(name).unwrap().center());
    }

    fn placed_named(&self, name: &str) -> Option<LogicalRect> {
        every_item(&self.ui)
            .iter()
            .find(|item| label(item) == name && item.is_visible())
            .map(placed)
    }

    fn placed_text(&self, text: &str) -> Option<LogicalRect> {
        every_item(&self.ui)
            .iter()
            .find(|item| {
                item.downcast::<TextInput>()
                    .is_some_and(|input| input.as_pin_ref().text() == text)
            })
            .map(placed)
    }

    fn field(&self, name: &str) -> Option<LogicalPoint> {
        every_item(&self.ui)
            .into_iter()
            .find(|item| {
                item.downcast::<TextInput>().is_some()
                    && item.is_visible()
                    && field_label(item) == name
            })
            .map(|item| placed(&item).center())
    }

    fn write(&self, name: &str, text: &str) {
        self.until(name, || self.field(name).is_some());
        self.wait(SHORT_MOVEMENT);
        self.press(self.field(name).unwrap());
        self.show_keyboard(self.keyboard());
        self.write_on(text);
        self.show_keyboard(0.0);
    }

    fn write_on(&self, text: &str) {
        for letter in text.chars() {
            let text = slint::SharedString::from(letter);

            for event in [
                WindowEvent::KeyPressed { text: text.clone() },
                WindowEvent::KeyReleased { text },
            ] {
                self.ui.window().dispatch_event(event);
            }
            step(&self.pump, FRAME);
        }
    }

    fn starting(&self, start: &str) -> String {
        let find = || {
            self.offered()
                .into_iter()
                .find(|name| name.starts_with(start))
        };

        self.until(start, || find().is_some());
        find().unwrap()
    }

    fn containing(&self, part: &str) -> String {
        let find = || self.offered().into_iter().find(|name| name.contains(part));

        self.until(part, || find().is_some());
        find().unwrap()
    }

    fn written_fields(&self) -> Vec<String> {
        every_item(&self.ui)
            .iter()
            .filter(|item| {
                item.is_visible()
                    && item
                        .downcast::<TextInput>()
                        .is_some_and(|input| input.as_pin_ref().enabled())
            })
            .map(field_label)
            .collect()
    }

    fn lowest(&self, name: &str) -> LogicalPoint {
        super::clickables(&every_item(&self.ui))
            .into_iter()
            .filter(|clickable| label(&clickable.control) == name)
            .map(|clickable| clickable.rect.center())
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap()
    }

    fn press_topmost(&self, name: &str) {
        let topmost = super::clickables(&every_item(&self.ui))
            .into_iter()
            .find(|clickable| label(&clickable.control) == name)
            .unwrap();

        self.press(topmost.rect.center());
    }

    fn open_named(&self, name: &str) {
        self.find_by_scrolling(name);
        self.press_named(name);
    }

    fn find_by_scrolling(&self, name: &str) {
        let middle =
            LogicalPoint::new(self.size.width as f32 / 2.0, self.size.height as f32 * 0.62);
        let barred = self.ui.global::<Form>().get_phone();
        let lowest = self.size.height as f32 - if barred { super::BAR } else { 0.0 };
        let reached = || {
            self.named(name)
                .is_some_and(|rect| rect.center().y < lowest && rect.center().y > 60.0)
        };

        for _ in 0..14 {
            if reached() {
                return;
            }
            self.drag(middle, 0.0, -180.0);
            self.rest();
        }

        panic!("{name} is not among {:?}", self.offered());
    }
}
