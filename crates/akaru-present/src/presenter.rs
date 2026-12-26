use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use akaru_player::{PlayerError, PlayerSession, VideoFit, display::DisplayMatchSettings};
#[cfg(not(target_os = "android"))]
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Image, PlatformError};

#[cfg(target_os = "linux")]
use crate::subsurface::{SubsurfaceError, WaylandFeedback, WaylandSubsurfacePresenter};
#[cfg(target_os = "android")]
use crate::surface_view::SurfaceViewPresenter;
use crate::{
    FrameCapture, FrostRegion, GlUnderlayPresenter, PresentationPath, PresenterStatistics,
    UnderlayError, VideoFrame, software::SoftwarePresenter,
};
#[cfg(target_os = "ios")]
use crate::{
    avfoundation::{AvFoundationError, AvFoundationPresenter},
    glass,
};

const DRAWS_WITH_METAL: bool = cfg!(target_os = "ios");

pub(crate) type ReadyHook = Box<dyn FnOnce()>;
pub(crate) type FrameHook = Box<dyn FnMut()>;

pub(crate) fn redraw_callback<C: ComponentHandle + 'static>(
    component: &C,
) -> Arc<dyn Fn() + Send + Sync> {
    let weak = component.as_weak();
    let scheduled = Arc::new(AtomicBool::new(false));

    Arc::new(move || {
        if scheduled.swap(true, Ordering::AcqRel) {
            return;
        }

        let weak = weak.clone();
        let scheduled = Arc::clone(&scheduled);

        let _ = slint::invoke_from_event_loop(move || {
            scheduled.store(false, Ordering::Release);
            if let Some(component) = weak.upgrade() {
                component.window().request_redraw();
            }
        });
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresenterPreference {
    #[default]
    Auto,
    OpenGl,
}

#[derive(Debug, thiserror::Error)]
pub enum DesktopPresenterError {
    #[error("obtaining the native window failed: {0}")]
    Window(PlatformError),
    #[error(transparent)]
    Underlay(#[from] UnderlayError),
    #[error("the software video presenter could not start: {0}")]
    Software(#[source] PlayerError),
    #[cfg(target_os = "android")]
    #[error("mpv could not change where it draws: {0}")]
    Output(#[source] PlayerError),
    #[cfg(target_os = "ios")]
    #[error(transparent)]
    AvFoundation(#[from] AvFoundationError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub enum DesktopPresenter {
    #[cfg(target_os = "linux")]
    Wayland(WaylandSubsurfacePresenter),
    #[cfg(target_os = "android")]
    SurfaceView(SurfaceViewPresenter),
    #[cfg(target_os = "ios")]
    AvFoundation(AvFoundationPresenter),
    Software(SoftwarePresenter),
    OpenGl {
        presenter: GlUnderlayPresenter,
        #[cfg(target_os = "linux")]
        fallback: Option<SubsurfaceError>,
    },
}

impl DesktopPresenter {
    pub async fn attach_component<C: ComponentHandle + 'static>(
        component: &C,
        session: &Arc<PlayerSession>,
        preference: PresenterPreference,
    ) -> Result<Self, DesktopPresenterError> {
        #[cfg(not(target_os = "android"))]
        component
            .window()
            .winit_window()
            .await
            .map_err(DesktopPresenterError::Window)?;

        #[cfg(target_os = "ios")]
        if preference == PresenterPreference::Auto {
            let presenter = AvFoundationPresenter::attach(component, session)?;

            drop(session.set_render_output(None));
            return Ok(Self::AvFoundation(presenter));
        }
        if DRAWS_WITH_METAL {
            return Self::attach_software(component, session);
        }

        #[cfg(target_os = "linux")]
        let fallback = if preference == PresenterPreference::Auto {
            match WaylandSubsurfacePresenter::attach_component(component, session) {
                Ok(presenter) => return Ok(Self::Wayland(presenter)),
                Err(SubsurfaceError::Notifier(UnderlayError::NotifierUnsupported)) => {
                    return Self::attach_software(component, session);
                }
                Err(SubsurfaceError::Notifier(error)) => return Err(error.into()),
                Err(error) => Some(error),
            }
        } else {
            None
        };

        #[cfg(target_os = "android")]
        {
            if preference == PresenterPreference::Auto {
                match SurfaceViewPresenter::attach(session) {
                    Ok(presenter) => return Ok(Self::SurfaceView(presenter)),
                    Err(error) => eprintln!("akaru-present: the window shows the video: {error}"),
                }
            }

            session
                .window_output()
                .hand_to_render_api()
                .map_err(DesktopPresenterError::Output)?;
        }

        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _ = preference;

        let presenter =
            match GlUnderlayPresenter::attach_component(component, session.render_source()) {
                Ok(presenter) => presenter,
                Err(UnderlayError::NotifierUnsupported) => {
                    return Self::attach_software(component, session);
                }
                Err(error) => return Err(error.into()),
            };

        drop(session.set_render_output(None));
        Ok(Self::OpenGl {
            presenter,
            #[cfg(target_os = "linux")]
            fallback,
        })
    }

    pub fn attach_software<C: ComponentHandle + 'static>(
        component: &C,
        session: &Arc<PlayerSession>,
    ) -> Result<Self, DesktopPresenterError> {
        if DRAWS_WITH_METAL {
            drop(session.draw_on_request());
        }

        let presenter = SoftwarePresenter::attach(component, session)
            .map_err(DesktopPresenterError::Software)?;

        drop(session.set_render_output(None));
        Ok(Self::Software(presenter))
    }

    pub fn on_software_frame(&self, sink: impl Fn(Image) + 'static) {
        if let Self::Software(presenter) = self {
            presenter.set_sink(sink);
        }
    }

    pub fn path(&self) -> PresentationPath {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.path(),
            #[cfg(target_os = "android")]
            Self::SurfaceView(presenter) => presenter.path(),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => PresentationPath::AvFoundationLayer,
            Self::OpenGl { presenter, .. } => presenter.path(),
            Self::Software(_) => PresentationPath::Software,
        }
    }

    pub fn renderer_name(&self) -> Option<String> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => Some(presenter.renderer_name().into()),
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => Some("SurfaceView".into()),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => Some("AVFoundation".into()),
            Self::OpenGl { presenter, .. } => presenter.renderer_name(),
            Self::Software(_) => Some("libmpv software".into()),
        }
    }

    pub fn when_ready(&self, hook: impl FnOnce() + 'static) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.when_ready(hook),
            #[cfg(target_os = "android")]
            Self::SurfaceView(presenter) => presenter.when_ready(Box::new(hook)),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => hook(),
            Self::OpenGl { presenter, .. } => presenter.when_ready(hook),
            Self::Software(presenter) => presenter.when_ready(Box::new(hook)),
        }
    }

    pub fn on_frame(&self, hook: impl FnMut() + 'static) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.on_frame(hook),
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => drop(hook),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => drop(hook),
            Self::OpenGl { presenter, .. } => presenter.on_frame(hook),
            Self::Software(presenter) => presenter.on_frame(Box::new(hook)),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.set_visible(visible),
            #[cfg(target_os = "android")]
            Self::SurfaceView(presenter) => presenter.set_visible(visible),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(presenter) => presenter.set_visible(visible),
            Self::OpenGl { presenter, .. } => presenter.set_visible(visible),
            Self::Software(presenter) => presenter.set_visible(visible),
        }
    }

    pub fn supports_capture(&self) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(_) => false,
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => false,
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => false,
            Self::OpenGl { presenter, .. } => presenter.supports_capture(),
            Self::Software(_) => true,
        }
    }

    pub fn start_capture(&self, capture: Box<dyn FrameCapture>) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(_) => {
                drop(capture);
                false
            }
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => {
                drop(capture);
                false
            }
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => {
                drop(capture);
                false
            }
            Self::OpenGl { presenter, .. } => presenter.start_capture(capture),
            Self::Software(presenter) => {
                presenter.start_capture(capture);
                true
            }
        }
    }

    pub fn stop_capture(&self) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(_) => {}
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => {}
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => {}
            Self::OpenGl { presenter, .. } => presenter.stop_capture(),
            Self::Software(presenter) => presenter.stop_capture(),
        }
    }

    pub fn set_frost_regions(&self, regions: Option<Arc<[FrostRegion]>>) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.set_frost_regions(regions),
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => {}
            #[cfg(target_os = "ios")]
            Self::AvFoundation(presenter) => presenter.set_frost_regions(regions),
            Self::OpenGl { presenter, .. } => presenter.set_frost_regions(regions),
            Self::Software(_) => {}
        }
    }

    pub fn offers_liquid_glass(&self) -> bool {
        #[cfg(target_os = "ios")]
        if let Self::AvFoundation(_) = self {
            return glass::is_offered();
        }

        false
    }

    pub fn dim_film(&self, depth: f32) {
        #[cfg(target_os = "ios")]
        if let Self::AvFoundation(presenter) = self {
            presenter.dim_film(depth);
        }

        #[cfg(not(target_os = "ios"))]
        let _ = depth;
    }

    pub fn set_video_frame(&self, frame: Option<VideoFrame>) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.set_video_frame(frame),
            #[cfg(target_os = "android")]
            Self::SurfaceView(presenter) => presenter.set_video_frame(frame),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(presenter) => presenter.set_video_frame(frame),
            Self::OpenGl { presenter, .. } => presenter.set_video_frame(frame),
            Self::Software(_) => {}
        }
    }

    pub fn set_frame_rate(&self, frame_rate: Option<f64>) {
        #[cfg(target_os = "android")]
        if let Self::SurfaceView(presenter) = self {
            presenter.set_frame_rate(frame_rate);
        }

        #[cfg(not(target_os = "android"))]
        let _ = frame_rate;
    }

    pub fn moves_video(&self) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.moves_video(),
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => true,
            #[cfg(target_os = "ios")]
            Self::AvFoundation(_) => true,
            Self::OpenGl { presenter, .. } => presenter.moves_video(),
            Self::Software(_) => true,
        }
    }

    pub fn fit_video(&self, fit: VideoFit) -> bool {
        #[cfg(target_os = "ios")]
        if let Self::AvFoundation(presenter) = self {
            presenter.fit_video(fit);
            return true;
        }

        #[cfg(not(target_os = "ios"))]
        let _ = fit;

        false
    }

    pub fn follow_film(&self) {
        #[cfg(target_os = "ios")]
        if let Self::AvFoundation(presenter) = self {
            presenter.follow_film();
        }
    }

    pub fn set_display_settings(&self, settings: DisplayMatchSettings) {
        #[cfg(target_os = "linux")]
        if let Self::Wayland(presenter) = self {
            presenter.set_display_settings(settings);
        }

        #[cfg(not(target_os = "linux"))]
        let _ = settings;
    }

    pub fn statistics(&self) -> PresenterStatistics {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.statistics(),
            #[cfg(target_os = "android")]
            Self::SurfaceView(presenter) => presenter.statistics(),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(presenter) => presenter.statistics(),
            Self::OpenGl { presenter, .. } => presenter.statistics(),
            Self::Software(presenter) => presenter.statistics(),
        }
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.first_video_frame(),
            #[cfg(target_os = "android")]
            Self::SurfaceView(_) => None,
            #[cfg(target_os = "ios")]
            Self::AvFoundation(presenter) => presenter.first_video_frame(),
            Self::OpenGl { presenter, .. } => presenter.first_video_frame(),
            Self::Software(presenter) => presenter.first_video_frame(),
        }
    }

    pub fn failure(&self) -> Option<String> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.failure(),
            #[cfg(target_os = "android")]
            Self::SurfaceView(presenter) => presenter.failure(),
            #[cfg(target_os = "ios")]
            Self::AvFoundation(presenter) => presenter.failure(),
            Self::OpenGl { presenter, .. } => presenter.failure(),
            Self::Software(presenter) => presenter.failure(),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn wayland_feedback(&self) -> Option<WaylandFeedback> {
        match self {
            Self::Wayland(presenter) => presenter.feedback(),
            Self::OpenGl { .. } => None,
            Self::Software(_) => None,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn fallback(&self) -> Option<&SubsurfaceError> {
        match self {
            Self::Wayland(_) => None,
            Self::OpenGl { fallback, .. } => fallback.as_ref(),
            Self::Software(_) => None,
        }
    }
}
