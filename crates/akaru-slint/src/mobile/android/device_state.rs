use akaru_app::Device;
use jni::sys::{JNIEnv, jboolean, jclass};

use crate::mobile::device::known;

pub fn device() -> Device {
    known().clone()
}

#[unsafe(export_name = "Java_app_akaru_mobile_DeviceState_savesPower")]
extern "system" fn saves_power(_env: *mut JNIEnv, _class: jclass, saving: jboolean) {
    known().save_power(saving);
}

#[unsafe(export_name = "Java_app_akaru_mobile_DeviceState_runsHot")]
extern "system" fn runs_hot(_env: *mut JNIEnv, _class: jclass, hot: jboolean) {
    known().heat(hot);
}

#[unsafe(export_name = "Java_app_akaru_mobile_DeviceState_losesNetwork")]
extern "system" fn loses_network(_env: *mut JNIEnv, _class: jclass) {
    known().lose_network();
}

#[unsafe(export_name = "Java_app_akaru_mobile_DeviceState_usesNetwork")]
extern "system" fn uses_network(
    _env: *mut JNIEnv,
    _class: jclass,
    metered: jboolean,
    low_data: jboolean,
) {
    known().follow_network(metered, low_data);
}

#[unsafe(export_name = "Java_app_akaru_mobile_DeviceState_runsShortOfMemory")]
extern "system" fn runs_short_of_memory(_env: *mut JNIEnv, _class: jclass) {
    known().run_short_of_memory();
}
