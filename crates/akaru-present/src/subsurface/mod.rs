mod color;
mod egl;
mod protocol;
mod worker;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};

use akaru_player::{PlayerError, PlayerSession, display::DisplayMatchSettings};
use parking_lot::Mutex;
use raw_window_handle::HandleError;
use slint::{ComponentHandle, RenderingState, Window, WindowHandle};
use wayland_backend::client::InvalidId;
use wayland_client::{
    DispatchError,
    globals::{BindError, GlobalError},
    protocol::wl_subsurface::WlSubsurface,
};

use crate::{
    FrostRegion, PresentationPath, PresenterStatistics, UnderlayError, VideoFrame,
    presenter::{FrameHook, ReadyHook, VideoRect},
    subsurface::{egl::EglError, protocol::Surface},
};

#[derive(Debug, thiserror::Error)]
pub enum SubsurfaceError {
    #[error("the window has no display handle: {0}")]
    DisplayHandle(HandleError),
    #[error("the window has no surface handle: {0}")]
    WindowHandle(HandleError),
    #[error("the window is outside Wayland")]
    NotWayland,
    #[error("opening Slint's Wayland surface failed: {0}")]
    ParentSurface(InvalidId),
    #[error("discovering Wayland globals failed: {0}")]
    Globals(#[from] GlobalError),
    #[error("binding wl_compositor failed: {0}")]
    Compositor(BindError),
    #[error("binding wl_subcompositor failed: {0}")]
    Subcompositor(BindError),
    #[error("binding wp_viewporter failed: {0}")]
    Viewporter(BindError),
    #[error("dispatching Wayland events failed: {0}")]
    Dispatch(DispatchError),
    #[error(transparent)]
    Egl(#[from] EglError),
    #[error("creating the mpv render context failed: {0}")]
    RenderContext(PlayerError),
    #[error("configuring mpv's output color failed: {0}")]
    RenderOutput(PlayerError),
    #[error("rendering the video frame failed: {0}")]
    RenderFrame(PlayerError),
    #[error("the player session closed before video setup")]
    SessionClosed,
    #[error("spawning the Wayland video thread failed: {0}")]
    ThreadSpawn(std::io::Error),
    #[error("the Wayland video thread stopped during setup: {0}")]
    ThreadExited(mpsc::RecvError),
    #[error(transparent)]
    Notifier(#[from] UnderlayError),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WaylandFeedback {
    pub presented: u64,
    pub discarded: u64,
    pub first_frame: Option<Instant>,
    newest: u64,
}

impl WaylandFeedback {
    fn shown(&mut self, frame: u64) {
        if frame <= self.newest {
            return;
        }

        self.presented += 1;
        self.discarded += frame - self.newest - 1;
        self.newest = frame;
        self.first_frame.get_or_insert_with(Instant::now);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Geometry {
    width: i32,
    height: i32,
    pixel_width: i32,
    pixel_height: i32,
    pixel_origin: [i32; 2],
}

impl Geometry {
    fn new(window: &Window, rect: Option<VideoRect>) -> Option<(i32, i32, Self)> {
        let scale = window.scale_factor();
        let physical = window.size();

        let logical = physical.to_logical(scale);
        let full_window = rect.is_none();
        let rect = rect.unwrap_or(VideoRect {
            x: 0,
            y: 0,
            width: logical.width.round() as i32,
            height: logical.height.round() as i32,
        });

        let (pixel_width, pixel_height) = if full_window {
            (physical.width as i32, physical.height as i32)
        } else {
            (
                (rect.width as f32 * scale).round() as i32,
                (rect.height as f32 * scale).round() as i32,
            )
        };

        (rect.width > 0 && rect.height > 0 && pixel_width > 0 && pixel_height > 0).then_some((
            rect.x,
            rect.y,
            Self {
                width: rect.width,
                height: rect.height,
                pixel_width,
                pixel_height,
                pixel_origin: [rect.x, rect.y].map(|edge| (edge as f32 * scale).round() as i32),
            },
        ))
    }
}

#[derive(Clone)]
struct Control {
    geometry: Option<Geometry>,
    scene: Scene,
    settings: DisplayMatchSettings,
    closed: bool,
}

#[derive(Default)]
struct Status {
    statistics: PresenterStatistics,
    feedback: Option<WaylandFeedback>,
    first_frame: Option<Instant>,
    hdr_output: bool,
    fixed_picture: bool,
    preferred_peak: Option<u32>,
    failure: Option<SubsurfaceError>,
}

struct Shared {
    control: Mutex<Control>,
    status: Mutex<Status>,
    redraw_requests: AtomicU64,
}

struct Running {
    worker: RefCell<Option<JoinHandle<()>>>,
    wake: SyncSender<()>,
    shared: Arc<Shared>,
}

impl Running {
    fn stop(&self) {
        self.shared.control.lock().closed = true;

        let _ = self.wake.try_send(());

        if let Some(worker) = self.worker.borrow_mut().take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone, Default, PartialEq)]
struct Scene {
    frost_regions: Option<Arc<[FrostRegion]>>,
    video_frame: Option<VideoFrame>,
}

struct UiState {
    running: Running,
    scene: RefCell<Scene>,
    subsurface: WlSubsurface,
    visible: Cell<bool>,
    ready: Cell<bool>,
    rect: Cell<Option<VideoRect>>,
    position: Cell<Option<(i32, i32)>>,
    ready_hooks: RefCell<Vec<ReadyHook>>,
    frame_hooks: RefCell<Vec<FrameHook>>,
}

impl UiState {
    fn before_rendering(&self, window: &Window) {
        let target = self
            .visible
            .get()
            .then(|| Geometry::new(window, self.rect.get()))
            .flatten();
        let geometry = target.map(|(x, y, geometry)| {
            if self.position.replace(Some((x, y))) != Some((x, y)) {
                self.subsurface.set_position(x, y);
            }
            geometry
        });

        {
            let mut control = self.running.shared.control.lock();

            let scene = self.scene.borrow();

            if control.geometry != geometry || control.scene != *scene {
                control.geometry = geometry;
                control.scene.clone_from(&scene);

                let _ = self.running.wake.try_send(());
            }
        }

        self.running.shared.status.lock().statistics.ui_frames += 1;

        if geometry.is_some() && !self.ready.replace(true) {
            let hooks = std::mem::take(&mut *self.ready_hooks.borrow_mut());

            for hook in hooks {
                hook();
            }
        }

        let mut hooks = std::mem::take(&mut *self.frame_hooks.borrow_mut());

        for hook in &mut hooks {
            hook();
        }

        let added = std::mem::replace(&mut *self.frame_hooks.borrow_mut(), hooks);

        self.frame_hooks.borrow_mut().extend(added);
    }
}

pub struct WaylandSubsurfacePresenter {
    state: Rc<UiState>,
    renderer: String,
    redraw: Box<dyn Fn()>,
    _window: WindowHandle,
}

impl WaylandSubsurfacePresenter {
    pub fn attach_component<C: ComponentHandle + 'static>(
        component: &C,
        session: &Arc<PlayerSession>,
    ) -> Result<Self, SubsurfaceError> {
        let window = component.window();
        let handle = window.window_handle();
        let (surface, queue, protocol_state) = Surface::create(&handle)?;
        let subsurface = surface.subsurface.clone();
        let shared = Arc::new(Shared {
            control: Mutex::new(Control {
                geometry: None,
                scene: Scene::default(),
                settings: DisplayMatchSettings::default(),
                closed: false,
            }),
            status: Mutex::new(Status::default()),
            redraw_requests: AtomicU64::new(0),
        });
        let worker_shared = Arc::clone(&shared);
        let session = Arc::downgrade(session);
        let (wake, updates) = mpsc::sync_channel(1);
        let worker_wake = wake.clone();
        let (initialized, setup) = mpsc::sync_channel(1);

        let worker = thread::Builder::new()
            .name("akaru-wayland-video".into())
            .spawn(move || {
                worker::run(
                    surface,
                    queue,
                    protocol_state,
                    session,
                    &worker_shared,
                    (worker_wake, updates),
                    initialized,
                );
            })
            .map_err(SubsurfaceError::ThreadSpawn)?;
        let running = Running {
            worker: RefCell::new(Some(worker)),
            wake,
            shared,
        };
        let renderer = setup.recv().map_err(SubsurfaceError::ThreadExited)??;
        let state = Rc::new(UiState {
            running,
            scene: RefCell::default(),
            subsurface,
            visible: Cell::new(true),
            ready: Cell::new(false),
            rect: Cell::new(None),
            position: Cell::new(None),
            ready_hooks: RefCell::default(),
            frame_hooks: RefCell::default(),
        });
        let weak_state = Rc::downgrade(&state);
        let weak_component = component.as_weak();
        let redrawn = component.as_weak();

        window
            .set_rendering_notifier(move |rendering, _| {
                let Some(state) = weak_state.upgrade() else {
                    return;
                };
                match rendering {
                    RenderingState::BeforeRendering => {
                        if let Some(component) = weak_component.upgrade() {
                            state.before_rendering(component.window());
                        }
                    }
                    RenderingState::RenderingTeardown => state.running.stop(),
                    _ => {}
                }
            })
            .map_err(UnderlayError::from)?;
        window.request_redraw();

        Ok(Self {
            state,
            renderer,
            redraw: Box::new(move || {
                if let Some(component) = redrawn.upgrade() {
                    component.window().request_redraw();
                }
            }),
            _window: handle,
        })
    }

    pub fn path(&self) -> PresentationPath {
        PresentationPath::WaylandSubsurface
    }

    pub fn renderer_name(&self) -> &str {
        &self.renderer
    }

    pub fn set_visible(&self, visible: bool) {
        self.state.visible.set(visible);
        if !visible {
            self.set_frost_regions(None);
            self.set_video_frame(None);
        }
        (self.redraw)();
    }

    pub fn set_video_rect(&self, rect: Option<VideoRect>) {
        self.state.rect.set(rect);
        (self.redraw)();
    }

    pub(crate) fn set_frost_regions(&self, regions: Option<Arc<[FrostRegion]>>) {
        self.change_scene(|scene| scene.frost_regions = regions);
    }

    pub(crate) fn set_video_frame(&self, frame: Option<VideoFrame>) {
        self.change_scene(|scene| scene.video_frame = frame);
    }

    fn change_scene(&self, change: impl FnOnce(&mut Scene)) {
        let mut scene = self.state.scene.borrow_mut();

        let before = scene.clone();

        change(&mut scene);

        if *scene != before {
            (self.redraw)();
        }
    }

    pub(crate) fn moves_video(&self) -> bool {
        !self.state.running.shared.status.lock().fixed_picture
    }

    pub fn set_display_settings(&self, settings: DisplayMatchSettings) {
        self.state.running.shared.control.lock().settings = settings;

        let _ = self.state.running.wake.try_send(());
    }

    pub fn when_ready(&self, hook: impl FnOnce() + 'static) {
        if self.state.ready.get() {
            hook();
        } else {
            self.state.ready_hooks.borrow_mut().push(Box::new(hook));
        }
    }

    pub fn on_frame(&self, hook: impl FnMut() + 'static) {
        self.state.frame_hooks.borrow_mut().push(Box::new(hook));
    }

    pub fn statistics(&self) -> PresenterStatistics {
        let shared = &self.state.running.shared;

        PresenterStatistics {
            redraw_requests: shared.redraw_requests.load(Ordering::Relaxed),
            ..shared.status.lock().statistics
        }
    }

    pub fn feedback(&self) -> Option<WaylandFeedback> {
        self.state.running.shared.status.lock().feedback
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        self.state.running.shared.status.lock().first_frame
    }

    pub fn hdr_output(&self) -> bool {
        self.state.running.shared.status.lock().hdr_output
    }

    pub fn preferred_hdr_peak(&self) -> Option<u32> {
        self.state.running.shared.status.lock().preferred_peak
    }

    pub fn failure(&self) -> Option<String> {
        self.state
            .running
            .shared
            .status
            .lock()
            .failure
            .as_ref()
            .map(ToString::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::WaylandFeedback;

    #[test]
    fn a_frame_sent_again_with_new_blur_counts_once() {
        let mut feedback = WaylandFeedback::default();

        for frame in [1, 1, 2, 2, 2, 3] {
            feedback.shown(frame);
        }

        assert_eq!((feedback.presented, feedback.discarded), (3, 0));
    }

    #[test]
    fn a_frame_that_never_reached_the_screen_counts_as_discarded() {
        let mut feedback = WaylandFeedback::default();

        for frame in [1, 4, 5] {
            feedback.shown(frame);
        }

        assert_eq!((feedback.presented, feedback.discarded), (3, 2));
    }
}
