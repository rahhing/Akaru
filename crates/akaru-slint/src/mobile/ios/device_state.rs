use std::{
    ffi::{CStr, c_char, c_uint, c_void},
    ptr::{self, NonNull},
    sync::Once,
};

use akaru_app::Device;
use block2::{Block, RcBlock};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSProcessInfo,
    NSProcessInfoPowerStateDidChangeNotification, NSProcessInfoThermalState,
    NSProcessInfoThermalStateDidChangeNotification,
};
use objc2_ui_kit::UIApplicationDidReceiveMemoryWarningNotification;

use crate::mobile::device::known;

const QUEUE: &CStr = c"app.akaru.device-state";
const UNSATISFIED: c_uint = 2;

static FOLLOWED: Once = Once::new();

type Monitor = *mut c_void;
type Path = *mut c_void;
type Queue = *mut c_void;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> Monitor;
    fn nw_path_monitor_set_queue(monitor: Monitor, queue: Queue);
    fn nw_path_monitor_set_update_handler(monitor: Monitor, handler: &Block<dyn Fn(Path)>);
    fn nw_path_monitor_start(monitor: Monitor);
    fn nw_path_get_status(path: Path) -> c_uint;
    fn nw_path_is_expensive(path: Path) -> bool;
    fn nw_path_is_constrained(path: Path) -> bool;
}

unsafe extern "C" {
    fn dispatch_queue_create(name: *const c_char, attributes: *mut c_void) -> Queue;
}

pub fn device() -> Device {
    FOLLOWED.call_once(follow);

    known().clone()
}

fn follow() {
    tell_power();
    tell_warmth();
    observe(
        unsafe { NSProcessInfoPowerStateDidChangeNotification },
        tell_power,
    );
    observe(
        unsafe { NSProcessInfoThermalStateDidChangeNotification },
        tell_warmth,
    );
    observe(
        unsafe { UIApplicationDidReceiveMemoryWarningNotification },
        || known().run_short_of_memory(),
    );
    follow_network();
}

fn tell_power() {
    known().save_power(NSProcessInfo::processInfo().isLowPowerModeEnabled());
}

fn tell_warmth() {
    let warmth = NSProcessInfo::processInfo().thermalState();

    known().heat(warmth.0 >= NSProcessInfoThermalState::Serious.0);
}

fn observe(name: &NSNotificationName, heard: fn()) {
    let block = RcBlock::new(move |_notice: NonNull<NSNotification>| heard());

    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &block,
        );
    }
}

fn follow_network() {
    let told: RcBlock<dyn Fn(Path)> = RcBlock::new(|path: Path| {
        let (status, metered, low_data) = unsafe {
            (
                nw_path_get_status(path),
                nw_path_is_expensive(path),
                nw_path_is_constrained(path),
            )
        };

        if status == UNSATISFIED {
            known().lose_network();
        } else {
            known().follow_network(metered, low_data);
        }
    });

    known().lose_network();

    unsafe {
        let monitor = nw_path_monitor_create();
        let queue = dispatch_queue_create(QUEUE.as_ptr(), ptr::null_mut());

        nw_path_monitor_set_queue(monitor, queue);
        nw_path_monitor_set_update_handler(monitor, &told);
        nw_path_monitor_start(monitor);
    }
}
