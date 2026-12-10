use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use slint::WindowHandle;
use wayland_backend::{client::ObjectId, sys::client::Backend};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_compositor::WlCompositor,
        wl_region::WlRegion,
        wl_registry::{self, WlRegistry},
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::{
    presentation_time::client::{
        wp_presentation::WpPresentation,
        wp_presentation_feedback::{self, WpPresentationFeedback},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

use crate::subsurface::{
    SubsurfaceError, WaylandFeedback,
    color::{ColorEvents, ColorSurface},
};

pub(super) struct QueueState {
    pub(super) color: ColorEvents,
    pub(super) feedback: WaylandFeedback,
}

pub(super) struct Surface {
    pub(super) native_display: usize,
    pub(super) child: WlSurface,
    pub(super) subsurface: WlSubsurface,
    pub(super) viewport: WpViewport,
    pub(super) color: Option<ColorSurface>,
    pub(super) presentation: Option<WpPresentation>,
}

impl Surface {
    pub(super) fn create(
        window: &WindowHandle,
    ) -> Result<(Self, EventQueue<QueueState>, QueueState), SubsurfaceError> {
        let display = window
            .display_handle()
            .map_err(SubsurfaceError::DisplayHandle)?;
        let window = window
            .window_handle()
            .map_err(SubsurfaceError::WindowHandle)?;

        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) =
            (display.as_raw(), window.as_raw())
        else {
            return Err(SubsurfaceError::NotWayland);
        };

        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast()) }
                .map_err(SubsurfaceError::ParentSurface)?;

        let parent = WlSurface::from_id(&conn, id).map_err(SubsurfaceError::ParentSurface)?;
        let (globals, mut queue) = registry_queue_init::<QueueState>(&conn)?;
        let qh = queue.handle();

        let compositor = globals
            .bind::<WlCompositor, _, _>(&qh, 1..=4, ())
            .map_err(SubsurfaceError::Compositor)?;
        let subcompositor = globals
            .bind::<WlSubcompositor, _, _>(&qh, 1..=1, ())
            .map_err(SubsurfaceError::Subcompositor)?;
        let viewporter = globals
            .bind::<WpViewporter, _, _>(&qh, 1..=1, ())
            .map_err(SubsurfaceError::Viewporter)?;
        let presentation = globals.bind::<WpPresentation, _, _>(&qh, 1..=2, ()).ok();

        let child = compositor.create_surface(&qh, ());
        let subsurface = subcompositor.get_subsurface(&child, &parent, &qh, ());
        let viewport = viewporter.get_viewport(&child, &qh, ());
        let empty_region = compositor.create_region(&qh, ());

        child.set_input_region(Some(&empty_region));
        empty_region.destroy();

        subsurface.place_below(&parent);
        subsurface.set_desync();
        viewporter.destroy();
        subcompositor.destroy();

        let mut surface = Self {
            native_display: display.display.as_ptr() as usize,
            child,
            subsurface,
            viewport,
            color: None,
            presentation,
        };
        let mut state = QueueState {
            color: ColorEvents::default(),
            feedback: WaylandFeedback::default(),
        };

        surface.color =
            ColorSurface::create(&globals, &mut queue, &mut state, &surface.child, &parent)?;
        Ok((surface, queue, state))
    }

    pub(super) fn unmap(&self) {
        self.child.attach(None, 0, 0);
        self.child.commit();
    }

    pub(super) fn request_feedback(&self, queue: &QueueHandle<QueueState>) {
        if let Some(presentation) = &self.presentation {
            presentation.feedback(&self.child, queue, ());
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.color = None;
        if let Some(presentation) = &self.presentation {
            presentation.destroy();
        }
        self.viewport.destroy();
        self.subsurface.destroy();
        self.child.destroy();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for QueueState {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(QueueState: ignore WlCompositor);
delegate_noop!(QueueState: ignore WlSubcompositor);
delegate_noop!(QueueState: ignore WlSubsurface);
delegate_noop!(QueueState: ignore WlSurface);
delegate_noop!(QueueState: ignore WlRegion);
delegate_noop!(QueueState: ignore WpViewporter);
delegate_noop!(QueueState: ignore WpViewport);
delegate_noop!(QueueState: ignore WpPresentation);

impl Dispatch<WpPresentationFeedback, ()> for QueueState {
    fn event(
        state: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented { .. } => {
                state.feedback.presented += 1;
                state
                    .feedback
                    .first_frame
                    .get_or_insert_with(std::time::Instant::now);
            }
            wp_presentation_feedback::Event::Discarded => state.feedback.discarded += 1,
            _ => {}
        }
    }
}
