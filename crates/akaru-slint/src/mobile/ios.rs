use i_slint_core::with_existing_context;
use objc2::MainThreadMarker;
use objc2_ui_kit::UIApplication;
use slint::PlatformError;

pub fn select_backend() -> Result<(), PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia".into())
        .select()
}

pub fn open_link(address: &str) -> Result<(), PlatformError> {
    with_existing_context(|context| i_slint_core::open_url(address, context))?
}

pub fn keep_screen_on(on: bool) {
    if let Some(main) = MainThreadMarker::new() {
        UIApplication::sharedApplication(main).setIdleTimerDisabled(on);
    }
}
