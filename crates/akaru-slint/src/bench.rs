use std::{
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::{Duration, Instant as Clock},
};

use i_slint_core::{animations::Instant, lengths::LogicalEdges, window::WindowInner};
use image::{ExtendedColorType, ImageError};
use slint::{ComponentHandle, PlatformError, Timer, TimerMode, Weak};

use crate::{AppWindow, Form, LibraryData, Styles, artwork_store::ArtworkStore};

mod finger;
mod frames;
mod reader;

use finger::Step;
pub use finger::{Finger, FingerError};
pub use frames::{Frames, Spread};
pub use reader::{Reader, UnknownReader};

const SETTLE: Duration = Duration::from_secs(3);
const PAUSE: Duration = Duration::from_millis(500);
const TICK: Duration = Duration::from_millis(1);
const STEPS_A_SECOND: u32 = 60;
const PHONE_EDGES: LogicalEdges = LogicalEdges::new(47.0, 34.0, 0.0, 0.0);

pub const SPEED: f32 = 3000.0;

#[derive(Debug, thiserror::Error)]
enum PictureError {
    #[error("the window could not be drawn into a picture")]
    Draw(#[from] PlatformError),
    #[error("the picture of the scroll benchmark could not be written")]
    Save(#[from] ImageError),
}

#[derive(Clone)]
pub struct Plan {
    pub length: Duration,
    pub first: Option<Finger>,
    pub finger: Finger,
    pub steps_a_second: u32,
    pub style: Option<String>,
    pub reader: Option<Reader>,
    pub pictures: Option<PathBuf>,
}

pub struct ScrollBench {
    plan: Plan,
    frames: Rc<Frames>,
    artwork: Rc<ArtworkStore>,
    next: Timer,
    tick: Timer,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            length: Duration::from_secs(8),
            first: None,
            finger: Finger::default(),
            steps_a_second: STEPS_A_SECOND,
            style: None,
            reader: None,
            pictures: None,
        }
    }
}

impl ScrollBench {
    pub fn start(
        ui: &AppWindow,
        plan: &Plan,
        frames: Rc<Frames>,
        artwork: Rc<ArtworkStore>,
    ) -> Rc<Self> {
        let bench = Rc::new(Self {
            plan: plan.clone(),
            frames,
            artwork,
            next: Timer::default(),
            tick: Timer::default(),
        });

        if let Some(style) = &plan.style {
            ui.global::<Styles>().invoke_choose(style.into());
        }
        if ui.global::<Form>().get_touch() {
            WindowInner::from_pub(ui.window()).set_window_item_safe_area(PHONE_EDGES);
        }

        bench.after(ui, SETTLE, Self::prepare);
        bench
    }

    fn after(self: &Rc<Self>, ui: &AppWindow, wait: Duration, then: fn(&Rc<Self>, &AppWindow)) {
        let weak_bench = Rc::downgrade(self);
        let handle = ui.as_weak();

        self.next.start(TimerMode::SingleShot, wait, move || {
            if let (Some(bench), Some(ui)) = (weak_bench.upgrade(), handle.upgrade()) {
                then(&bench, &ui);
            }
        });
    }

    fn prepare(self: &Rc<Self>, ui: &AppWindow) {
        if let Some(reader) = self.plan.reader {
            reader.open(ui);
            self.after(ui, SETTLE, Self::warm_up);
        } else {
            self.warm_up(ui);
        }
    }

    fn warm_up(self: &Rc<Self>, ui: &AppWindow) {
        let Some(first) = &self.plan.first else {
            self.show(ui);
            return;
        };
        let steps = first.steps(self.size(ui), self.plan.steps_a_second);
        let lasts = steps.iter().map(|step| step.lasts).sum::<Duration>();

        move_finger(ui.as_weak(), steps, lasts);
        self.after(ui, lasts + SETTLE, Self::show);
    }

    fn show(self: &Rc<Self>, ui: &AppWindow) {
        self.keep_picture(ui, "start.png");
        self.after(ui, PAUSE, Self::run);
    }

    fn run(self: &Rc<Self>, ui: &AppWindow) {
        println!("measuring for {:.1} s", self.plan.length.as_secs_f64());
        self.frames.count();

        if ui.global::<Form>().get_touch() {
            let steps = self
                .plan
                .finger
                .steps(self.size(ui), self.plan.steps_a_second);

            move_finger(ui.as_weak(), steps, self.plan.length);
        } else {
            self.scroll_library(ui);
        }

        self.after(ui, self.plan.length, Self::finish);
    }

    fn scroll_library(&self, ui: &AppWindow) {
        let started = Clock::now();
        let handle = ui.as_weak();

        self.tick.start(TimerMode::Repeated, TICK, move || {
            if let Some(ui) = handle.upgrade() {
                ui.global::<LibraryData>()
                    .set_scroll(-(SPEED * started.elapsed().as_secs_f32()));
                ui.window().request_redraw();
            }
        });
    }

    fn finish(self: &Rc<Self>, ui: &AppWindow) {
        self.tick.stop();

        match self.frames.report() {
            Some(report) => println!("{report}"),
            None => println!("no frames were rendered while scrolling"),
        }
        println!("artwork requests still pending: {}", self.artwork.pending());
        self.keep_picture(ui, "end.png");

        let _ignored = slint::quit_event_loop();
    }

    fn keep_picture(&self, ui: &AppWindow, name: &str) {
        let Some(folder) = &self.plan.pictures else {
            return;
        };

        if let Err(error) = picture(ui, &folder.join(name)) {
            eprintln!("akaru-slint: {error}");
        }
    }

    fn size(&self, ui: &AppWindow) -> slint::LogicalSize {
        ui.window().size().to_logical(ui.window().scale_factor())
    }
}

fn picture(ui: &AppWindow, file: &Path) -> Result<(), PictureError> {
    let shown = ui.window().take_snapshot()?;

    image::save_buffer(
        file,
        shown.as_bytes(),
        shown.width(),
        shown.height(),
        ExtendedColorType::Rgba8,
    )?;

    Ok(())
}

fn move_finger(ui: Weak<AppWindow>, steps: Vec<Step>, length: Duration) {
    thread::spawn(move || {
        let started = Clock::now();
        let mut due = started;

        for step in steps.into_iter().cycle() {
            let moved = ui.upgrade_in_event_loop(move |ui| {
                let now = Instant::now(WindowInner::from_pub(ui.window()).context());

                if let Some(event) = step.event(now) {
                    ui.window().dispatch_event(event);
                }
            });

            if moved.is_err() || started.elapsed() >= length {
                return;
            }

            due += step.lasts;
            thread::sleep(due.saturating_duration_since(Clock::now()));
        }
    });
}
