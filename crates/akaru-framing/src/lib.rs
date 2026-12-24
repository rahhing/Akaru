mod network;
mod place;
mod scan;
mod subject;

pub use place::{Placement, Quiet, Room, Surface, compose, place};
pub use scan::Picture;
pub use subject::{Head, Subject, analyze};
