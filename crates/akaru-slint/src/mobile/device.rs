use std::sync::OnceLock;

use akaru_app::Device;

static DEVICE: OnceLock<Device> = OnceLock::new();

pub(super) fn known() -> &'static Device {
    DEVICE.get_or_init(Device::handheld)
}
