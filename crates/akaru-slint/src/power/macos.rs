use std::{cell::RefCell, ffi::c_void, ptr};

use objc2_foundation::NSString;
use tokio::runtime::Handle;

use super::Mode;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        assertion_type: *const c_void,
        level: u32,
        name: *const c_void,
        assertion: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(assertion: u32) -> i32;
}

struct Assertion(u32);

impl Assertion {
    fn create(kind: &str) -> Option<Self> {
        let kind = NSString::from_str(kind);
        let reason = NSString::from_str("Akaru is playing media");
        let mut assertion = 0;

        let result = unsafe {
            IOPMAssertionCreateWithName(
                ptr::from_ref(&*kind).cast(),
                255,
                ptr::from_ref(&*reason).cast(),
                &raw mut assertion,
            )
        };

        (result == 0).then(|| Self(assertion))
    }
}

impl Drop for Assertion {
    fn drop(&mut self) {
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

#[derive(Default)]
pub struct Inhibitor {
    sleep: RefCell<Option<Assertion>>,
    display: RefCell<Option<Assertion>>,
}

impl Inhibitor {
    pub fn new(_runtime: &Handle) -> Self {
        Self::default()
    }

    pub(super) fn set(&self, mode: Option<Mode>) {
        if mode.is_none() {
            self.sleep.take();
        } else if self.sleep.borrow().is_none() {
            self.sleep
                .replace(Assertion::create("PreventUserIdleSystemSleep"));
        }

        if mode != Some(Mode::Video) {
            self.display.take();
        } else if self.display.borrow().is_none() {
            self.display
                .replace(Assertion::create("PreventUserIdleDisplaySleep"));
        }
    }
}
