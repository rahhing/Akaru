use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use satra_player::{PlayerSession, display::DisplayMatchSettings};
use slint::{ComponentHandle, PlatformError, winit_030::WinitWindowAccessor};

#[cfg(target_os = "linux")]
use crate::subsurface::{SubsurfaceError, WaylandFeedback, WaylandSubsurfacePresenter};
use crate::{
    FrostRegion, GlUnderlayPresenter, PresentationPath, PresenterStatistics, UnderlayError,
};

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
        component
            .window()
            .winit_window()
            .await
            .map_err(DesktopPresenterError::Window)?;

        #[cfg(target_os = "linux")]
        let fallback = if preference == PresenterPreference::Auto {
            match WaylandSubsurfacePresenter::attach_component(component, session) {
                Ok(presenter) => return Ok(Self::Wayland(presenter)),
                Err(SubsurfaceError::Notifier(error)) => return Err(error.into()),
                Err(error) => Some(error),
            }
        } else {
            None
        };
        #[cfg(not(target_os = "linux"))]
        let _ = preference;

        let presenter = GlUnderlayPresenter::attach_component(component, session.render_source())?;

        drop(session.set_render_output(None));
        Ok(Self::OpenGl {
            presenter,
            #[cfg(target_os = "linux")]
            fallback,
        })
    }

    pub fn path(&self) -> PresentationPath {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.path(),
            Self::OpenGl { presenter, .. } => presenter.path(),
        }
    }

    pub fn renderer_name(&self) -> Option<String> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => Some(presenter.renderer_name().into()),
            Self::OpenGl { presenter, .. } => presenter.renderer_name(),
        }
    }

    pub fn when_ready(&self, hook: impl FnOnce() + 'static) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.when_ready(hook),
            Self::OpenGl { presenter, .. } => presenter.when_ready(hook),
        }
    }

    pub fn on_frame(&self, hook: impl FnMut() + 'static) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.on_frame(hook),
            Self::OpenGl { presenter, .. } => presenter.on_frame(hook),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.set_visible(visible),
            Self::OpenGl { presenter, .. } => presenter.set_visible(visible),
        }
    }

    pub fn set_frost_regions(&self, regions: Option<Arc<[FrostRegion]>>) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.set_frost_regions(regions),
            Self::OpenGl { presenter, .. } => presenter.set_frost_regions(regions),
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
            Self::OpenGl { presenter, .. } => presenter.statistics(),
        }
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.first_video_frame(),
            Self::OpenGl { presenter, .. } => presenter.first_video_frame(),
        }
    }

    pub fn failure(&self) -> Option<String> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Wayland(presenter) => presenter.failure(),
            Self::OpenGl { presenter, .. } => presenter.failure(),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn wayland_feedback(&self) -> Option<WaylandFeedback> {
        match self {
            Self::Wayland(presenter) => presenter.feedback(),
            Self::OpenGl { .. } => None,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn fallback(&self) -> Option<&SubsurfaceError> {
        match self {
            Self::Wayland(_) => None,
            Self::OpenGl { fallback, .. } => fallback.as_ref(),
        }
    }
}
