use std::{process::ExitCode, sync::OnceLock};

use slint::{
    PlatformError,
    android::{AndroidApp, android_activity::WindowManagerFlags},
};

use crate::{LaunchError, Options, open_window, report};

static APP: OnceLock<AndroidApp> = OnceLock::new();

pub fn launch(app: AndroidApp) -> ExitCode {
    if let Some(folder) = app.internal_data_path() {
        akaru_app::keep_data_in(folder);
    }

    let started = APP.get_or_init(|| app).clone();

    report(start(started))
}

fn start(app: AndroidApp) -> Result<(), LaunchError> {
    slint::android::init(app).map_err(PlatformError::SetPlatformError)?;

    open_window(&Options::default())
}

pub fn select_backend() -> Result<(), PlatformError> {
    Ok(())
}

pub fn open_link(address: &str) -> Result<(), PlatformError> {
    webbrowser::open(address).map_err(|error| PlatformError::OtherError(error.into()))
}

pub fn keep_screen_on(on: bool) {
    let Some(app) = APP.get() else {
        return;
    };
    let (added, removed) = if on {
        (
            WindowManagerFlags::KEEP_SCREEN_ON,
            WindowManagerFlags::empty(),
        )
    } else {
        (
            WindowManagerFlags::empty(),
            WindowManagerFlags::KEEP_SCREEN_ON,
        )
    };

    app.set_window_flags(added, removed);
}
