use std::{
    ffi::{c_int, c_void},
    ptr,
};

use crate::PlayerError;

#[link(name = "avcodec")]
unsafe extern "C" {
    fn av_jni_set_java_vm(machine: *mut c_void, logger: *mut c_void) -> c_int;
}

#[expect(clippy::missing_safety_doc)]
pub unsafe fn use_java_machine(machine: *mut c_void) -> Result<(), PlayerError> {
    match unsafe { av_jni_set_java_vm(machine, ptr::null_mut()) } {
        0 => Ok(()),
        status => Err(PlayerError::JavaMachineRefused(status)),
    }
}
