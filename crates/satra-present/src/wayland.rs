use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use slint::Window;
use wayland_backend::sys::client::Backend;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalError, GlobalListContents, registry_queue_init},
    protocol::wl_registry::{self, WlRegistry},
};

#[derive(Debug, thiserror::Error)]
pub enum WaylandProbeError {
    #[error("the window has no display handle")]
    NoDisplayHandle,
    #[error("the window is not on a Wayland display")]
    NotWayland,
    #[error("reading the Wayland globals failed: {0}")]
    Globals(#[from] GlobalError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaylandGlobal {
    pub interface: String,
    pub version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubsurfaceSupport {
    pub subcompositor: Option<u32>,
    pub viewporter: Option<u32>,
    pub color_management: Option<u32>,
    pub presentation_time: Option<u32>,
    pub fractional_scale: Option<u32>,
    pub fifo: Option<u32>,
    pub commit_timing: Option<u32>,
}

impl SubsurfaceSupport {
    pub fn subsurface_path_available(&self) -> bool {
        self.subcompositor.is_some() && self.viewporter.is_some()
    }

    pub fn hdr_path_available(&self) -> bool {
        self.subsurface_path_available() && self.color_management.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaylandReport {
    pub globals: Vec<WaylandGlobal>,
}

impl WaylandReport {
    pub fn version_of(&self, interface: &str) -> Option<u32> {
        self.globals
            .iter()
            .filter(|global| global.interface == interface)
            .map(|global| global.version)
            .max()
    }

    pub fn subsurface_support(&self) -> SubsurfaceSupport {
        SubsurfaceSupport {
            subcompositor: self.version_of("wl_subcompositor"),
            viewporter: self.version_of("wp_viewporter"),
            color_management: self.version_of("wp_color_manager_v1"),
            presentation_time: self.version_of("wp_presentation"),
            fractional_scale: self.version_of("wp_fractional_scale_manager_v1"),
            fifo: self.version_of("wp_fifo_manager_v1"),
            commit_timing: self.version_of("wp_commit_timing_manager_v1"),
        }
    }
}

struct ProbeState;

impl Dispatch<WlRegistry, GlobalListContents> for ProbeState {
    fn event(
        _state: &mut Self,
        _registry: &WlRegistry,
        _event: wl_registry::Event,
        _contents: &GlobalListContents,
        _connection: &Connection,
        _queue: &QueueHandle<Self>,
    ) {
    }
}

pub fn probe(window: &Window) -> Result<WaylandReport, WaylandProbeError> {
    let handle = window.window_handle();
    let display = handle
        .display_handle()
        .map_err(|_| WaylandProbeError::NoDisplayHandle)?;
    let RawDisplayHandle::Wayland(wayland) = display.as_raw() else {
        return Err(WaylandProbeError::NotWayland);
    };

    let backend = unsafe { Backend::from_foreign_display(wayland.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    let (globals, _queue) = registry_queue_init::<ProbeState>(&connection)?;
    let mut globals: Vec<WaylandGlobal> = globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|global| WaylandGlobal {
            interface: global.interface,
            version: global.version,
        })
        .collect();

    globals.sort_by(|left, right| left.interface.cmp(&right.interface));
    Ok(WaylandReport { globals })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global(interface: &str, version: u32) -> WaylandGlobal {
        WaylandGlobal {
            interface: interface.into(),
            version,
        }
    }

    #[test]
    fn support_needs_a_subcompositor_and_a_viewporter() {
        let report = WaylandReport {
            globals: vec![
                global("wl_subcompositor", 1),
                global("wp_viewporter", 1),
                global("wp_color_manager_v1", 1),
            ],
        };
        let bare = WaylandReport {
            globals: vec![global("wl_subcompositor", 1)],
        };

        assert!(report.subsurface_support().hdr_path_available());
        assert!(!bare.subsurface_support().subsurface_path_available());
    }
}
