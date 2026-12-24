use akaru_player::PlayerSession;
use objc2::rc::Retained;
use objc2_av_foundation::AVSampleBufferDisplayLayer;

use crate::DesktopPresenter;

impl DesktopPresenter {
    pub fn floating_layer(&self) -> Option<Retained<AVSampleBufferDisplayLayer>> {
        None
    }

    pub fn stay_on(&self, _on: bool) {}
}

pub fn write_into_the_picture(_session: &PlayerSession, _on: bool) {}
