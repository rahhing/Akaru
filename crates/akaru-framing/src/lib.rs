mod bars;
mod network;
mod place;
mod scan;
mod subject;

pub use bars::Part;
pub use place::{Placement, Quiet, Room, Surface, compose, place};
pub use scan::Picture;
pub use subject::{Head, Subject, analyze};
