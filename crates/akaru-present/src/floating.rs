use objc2::rc::Retained;
use objc2_av_foundation::AVSampleBufferDisplayLayer;

use crate::DesktopPresenter;

impl DesktopPresenter {
    pub fn floating_layer(&self) -> Option<Retained<AVSampleBufferDisplayLayer>> {
        match self {
            Self::AvFoundation(presenter) => Some(presenter.display_layer()),
            Self::Software(_) | Self::OpenGl { .. } => None,
        }
    }

    pub fn stay_on(&self, on: bool) {
        if let Self::AvFoundation(presenter) = self {
            presenter.set_floating(on);
        }
    }
}
