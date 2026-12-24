#![cfg(target_os = "android")]

use slint::android::AndroidApp;

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    akaru_slint::launch(app)
}
