#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;

use i_slint_core::{platform::Clipboard, with_existing_context};
use slint::PlatformError;

#[cfg(target_os = "android")]
pub use self::android::{
    keep_screen_on, launch, lie_sideways, open_link, reduces_motion, select_backend, shared_folder,
    watch, with_subtitle_font,
};
#[cfg(target_os = "ios")]
pub use self::ios::{
    dress, keep_out_of_backups, keep_screen_on, lie_sideways, open_link, reduces_motion,
    select_backend, shared_folder, watch,
};

pub fn copy(text: &str) -> Result<(), PlatformError> {
    with_existing_context(|context| {
        context
            .platform()
            .set_clipboard_text(text, Clipboard::DefaultClipboard);
    })
}
