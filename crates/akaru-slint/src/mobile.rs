#[cfg(target_os = "android")]
mod android;
mod device;
#[cfg(target_os = "ios")]
mod ios;
mod light;
#[cfg(any(target_os = "android", test))]
mod typed;

use i_slint_core::{platform::Clipboard, with_existing_context};
use slint::PlatformError;

#[cfg(target_os = "android")]
pub use self::android::{
    close_sign_in, device, hold_the_edge, java, keep_downloads_going, keep_screen_on, launch,
    lie_sideways, links, offer_voices, open_link, open_sign_in, reduces_motion, reminders, run,
    select_backend, shared_folder, show_bars, small_window, tap, watch, with_subtitle_font,
};
#[cfg(target_os = "android")]
use self::android::{give_light_back, light_screen, screen_light};
#[cfg(target_os = "ios")]
pub use self::ios::{
    allow_more_files, close_sign_in, device, downloads_carried, dress, keep_downloads_going,
    keep_out_of_backups, keep_screen_on, lie_sideways, links, offer_voices, open_link,
    open_sign_in, reduces_motion, reminders, select_backend, shared_folder, show_seen,
    small_window, tap, watch, with_subtitle_font,
};
#[cfg(target_os = "ios")]
use self::ios::{give_light_back, light_screen, screen_light};
pub use self::light::ScreenLight;

pub fn copy(text: &str) -> Result<(), PlatformError> {
    let text = text.to_owned();

    on_main_thread(move || {
        let _copied = with_existing_context(|context| {
            context
                .platform()
                .set_clipboard_text(&text, Clipboard::DefaultClipboard);
        });
    })
}

fn on_main_thread(work: impl FnOnce() + Send + 'static) -> Result<(), PlatformError> {
    slint::invoke_from_event_loop(work).map_err(|error| PlatformError::OtherError(error.into()))
}
