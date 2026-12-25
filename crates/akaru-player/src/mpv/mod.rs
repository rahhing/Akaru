mod event;
mod handle;
mod node;
mod stream;
#[cfg(target_os = "ios")]
pub(crate) mod sys;

#[cfg(not(target_os = "ios"))]
pub(crate) use libmpv2_sys as sys;

pub use self::{
    event::EndFileReason,
    handle::PropertyValue,
    node::{MAX_NODE_BYTES, MAX_NODE_DEPTH, MAX_NODE_ENTRIES, NodeValue},
    stream::{ProtocolStream, ReadSeek},
};
pub(crate) use self::{
    event::MpvEvent,
    handle::{MpvHandle, NOBODY_WAITS},
};
