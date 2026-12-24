use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

use slint::{
    ComponentHandle, EventLoopError, PhysicalSize, PlatformError, Rgb8Pixel,
    platform::{
        EventLoopProxy, Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

use crate::{
    AppWindow, LaunchError, LibraryData, Options, VideoData,
    bench::{SPEED, Spread},
    loader::{self, Update},
    navigation::Page,
    router::Video,
    start_session,
};

const FRAME: Duration = Duration::from_millis(16);
const QUIET_FOR: Duration = Duration::from_millis(1500);
const SETTLE_LIMIT: Duration = Duration::from_secs(30);
const KEY_GAP: Duration = Duration::from_millis(400);
const FINAL_SETTLE: Duration = Duration::from_millis(1200);
const FRAME_BUDGET: Duration = Duration::from_micros(16_667);

type Event = Box<dyn FnOnce() + Send>;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("the software renderer couldn’t be set up")]
    Platform(#[from] PlatformError),
    #[error("the Slint platform was already initialised")]
    PlatformTaken(#[from] slint::platform::SetPlatformError),
    #[error("the screenshot couldn’t be written")]
    Save(#[from] image::ImageError),
    #[error("the interface couldn’t start")]
    Launch(#[source] Box<LaunchError>),
}

struct Proxy {
    events: Sender<Event>,
}

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Ok(())
    }

    fn invoke_from_event_loop(&self, event: Event) -> Result<(), EventLoopError> {
        self.events
            .send(event)
            .map_err(|_| EventLoopError::EventLoopTerminated)
    }
}

struct CapturePlatform {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
    events: Sender<Event>,
}

impl Platform for CapturePlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy {
            events: self.events.clone(),
        }))
    }
}

pub(crate) struct Pump {
    clock: Rc<Cell<Duration>>,
    events: Receiver<Event>,
    window: Rc<MinimalSoftwareWindow>,
    pixels: RefCell<Vec<Rgb8Pixel>>,
    width: usize,
}

impl Pump {
    fn step(&self) -> bool {
        let mut ran = false;

        while let Ok(event) = self.events.try_recv() {
            event();
            ran = true;
        }

        self.clock.set(self.clock.get() + FRAME);
        slint::platform::update_timers_and_animations();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.pixels.borrow_mut(), self.width);
        });

        ran
    }

    #[cfg(test)]
    pub(crate) fn pass(&self, duration: Duration) {
        let end = self.clock.get() + duration;

        while self.clock.get() < end {
            self.step();
        }
    }

    fn run_for(&self, duration: Duration) {
        let end = Instant::now() + duration;
        let shown_until = self.clock.get() + duration;

        while Instant::now() < end || self.clock.get() < shown_until {
            self.step();
            std::thread::sleep(FRAME);
        }
    }

    fn scroll_bench(&self, ui: &AppWindow, length: Duration, pending: impl Fn() -> usize) {
        let frames = (length.as_secs_f64() / FRAME.as_secs_f64()).ceil() as u32;
        let mut work = Vec::with_capacity(frames as usize);

        for frame in 0..frames {
            let started = Instant::now();

            ui.global::<LibraryData>()
                .set_scroll(-(SPEED * (FRAME * frame).as_secs_f32()));
            self.window.request_redraw();
            self.step();

            let spent = started.elapsed();

            work.push(spent);
            std::thread::sleep(FRAME.saturating_sub(spent));
        }

        let over_budget = work.iter().filter(|spent| **spent > FRAME_BUDGET).count();
        let distance = SPEED * (FRAME * frames).as_secs_f32();

        println!(
            "scrolled {distance:.0} px in {frames} software-rendered frames at {SPEED:.0} px/s"
        );
        if let Some(spread) = Spread::of(work) {
            println!("frame work (events, timers, layout, model updates, render): {spread}");
        }
        println!("frames over the 16.7 ms budget: {over_budget}");
        println!("artwork requests still pending: {}", pending());
    }

    fn settle(&self, ready: impl Fn() -> bool) {
        let started = Instant::now();
        let mut quiet_since = Instant::now();

        while started.elapsed() < SETTLE_LIMIT {
            if self.step() {
                quiet_since = Instant::now();
            }

            if quiet_since.elapsed() >= QUIET_FOR && ready() {
                return;
            }

            std::thread::sleep(FRAME);
        }
    }
}

fn setup(options: &Options) -> Result<(Pump, AppWindow), CaptureError> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    let (sender, receiver) = channel();

    slint::platform::set_platform(Box::new(CapturePlatform {
        window: window.clone(),
        clock: clock.clone(),
        events: sender,
    }))?;

    let pump = Pump {
        clock,
        events: receiver,
        window: window.clone(),
        pixels: RefCell::new(vec![
            Rgb8Pixel::default();
            options.width as usize * options.height as usize
        ]),
        width: options.width as usize,
    };
    let ui = AppWindow::new()?;

    window.set_size(PhysicalSize::new(options.width, options.height));
    ui.set_window_buttons(true);
    crate::form::connect(&ui, options.touch);
    ui.show()?;

    Ok((pump, ui))
}

pub fn capture(path: &Path, options: &Options) -> Result<(), CaptureError> {
    let (pump, ui) = setup(options)?;

    let session = start_session(&ui, options, Video::Still)
        .map_err(|error| CaptureError::Launch(Box::new(error)))?;
    let page = options
        .route
        .page(options)
        .map_err(|error| CaptureError::Launch(Box::new(error)))?;

    if page == Page::Discover {
        let updates = RefCell::new(Vec::new());

        session
            .runtime
            .block_on(loader::run(options.source, false, |update| {
                updates.borrow_mut().push(update)
            }));

        for update in updates.into_inner() {
            match update {
                Update::Catalog(catalog) => session.shell.install_catalog(catalog),
                Update::Artwork(artwork) => session.shell.install_artwork(artwork),
                Update::Failed(error) => session.shell.discover_failed(&error),
                Update::Outdated => session.shell.discover_outdated(),
            }
        }
    }

    session.router.start(page);
    pump.settle(|| {
        let still_ready = !matches!(session.router.current(), Page::Player(_))
            || ui.global::<VideoData>().get_still().size().width > 0;

        !session.router.loading() && session.artwork.pending() == 0 && still_ready
    });

    for key in &options.keys {
        ui.invoke_key(key.into(), false, false, false, false, false);
        pump.run_for(KEY_GAP);
    }

    pump.settle(|| session.artwork.pending() == 0);

    if let Some(plan) = &options.scroll_bench {
        pump.scroll_bench(&ui, plan.length, || session.artwork.pending());
    }

    pump.run_for(FINAL_SETTLE);

    save(
        path,
        &pump,
        PhysicalSize::new(options.width, options.height),
    )?;
    session.router.leave();
    drop(ui);

    Ok(())
}

fn save(path: &Path, pump: &Pump, size: PhysicalSize) -> Result<(), CaptureError> {
    let (width, height) = (size.width, size.height);

    pump.window.request_redraw();
    pump.step();

    let bytes: Vec<u8> = pump
        .pixels
        .borrow()
        .iter()
        .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
        .collect();
    let image = image::RgbImage::from_raw(width, height, bytes)
        .expect("the pixel buffer matches the window size");

    image.save(path)?;
    Ok(())
}

#[cfg(test)]
#[path = "skeleton_test.rs"]
mod skeleton_test;

#[cfg(all(test, target_os = "linux"))]
#[path = "mpris_test.rs"]
mod mpris_test;

#[cfg(all(test, target_os = "linux"))]
#[path = "player_test.rs"]
mod player_test;

#[cfg(all(test, target_os = "linux"))]
#[path = "small_window_test.rs"]
mod small_window_test;

#[cfg(test)]
#[path = "review_shots.rs"]
pub(crate) mod review_shots;

#[cfg(all(test, target_os = "linux"))]
#[path = "presence/exit_test.rs"]
mod presence_test;
