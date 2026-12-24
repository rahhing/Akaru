use std::path::PathBuf;

use i_slint_core::with_existing_context;
use objc2::MainThreadMarker;
use objc2_ui_kit::{UIAccessibilityIsReduceMotionEnabled, UIApplication};
use slint::{
    ComponentHandle, PlatformError,
    winit_030::{
        WinitWindowAccessor,
        winit::platform::ios::{ValidOrientations, WindowExtIOS},
    },
};

use crate::AppWindow;

#[unsafe(no_mangle)]
pub extern "C" fn akaru_start() {
    let _finished = crate::main();
}

pub fn shared_folder() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Documents"))
}

pub fn select_backend() -> Result<(), PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia".into())
        .select()
}

pub fn open_link(address: &str) -> Result<(), PlatformError> {
    with_existing_context(|context| i_slint_core::open_url(address, context))?
}

pub fn reduces_motion() -> bool {
    UIAccessibilityIsReduceMotionEnabled()
}

pub fn keep_screen_on(on: bool) {
    if let Some(main) = MainThreadMarker::new() {
        UIApplication::sharedApplication(main).setIdleTimerDisabled(on);
    }
}

pub fn lie_sideways(ui: &AppWindow, on: bool) {
    let orientations = if on {
        ValidOrientations::Landscape
    } else {
        ValidOrientations::LandscapeAndPortrait
    };

    ui.window().with_winit_window(|window| {
        window.set_valid_orientations(orientations);
        window.set_prefers_home_indicator_hidden(on);
        window.set_prefers_status_bar_hidden(on);
    });
}
