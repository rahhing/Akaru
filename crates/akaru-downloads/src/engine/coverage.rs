use crate::{error::DownloadErrorClass, model::Payload};

const RETRIES_FOR_TEN_MINUTES: u32 = 24;
const SMALL_LOSS: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Coverage {
    #[default]
    Steady,
    Patchy,
}

pub(super) struct Attempt<'a> {
    pub payload: &'a Payload,
    pub error: &'a DownloadErrorClass,
    pub loaded: u64,
    pub gained: u64,
    pub earlier: u32,
}

pub(super) struct Tally {
    pub attempts: u32,
    pub was_the_last: bool,
}

impl Coverage {
    pub(super) fn tally(self, attempt: &Attempt<'_>, usual_retries: u32) -> Tally {
        let is_patient = self == Self::Patchy && attempt.cost_little();

        let earlier = if is_patient && attempt.gained > 0 {
            0
        } else {
            attempt.earlier
        };
        let retries = if is_patient {
            usual_retries.max(RETRIES_FOR_TEN_MINUTES)
        } else {
            usual_retries
        };
        let attempts = earlier.saturating_add(1);

        Tally {
            attempts,
            was_the_last: attempt.error.is_permanent() || attempts > retries,
        }
    }
}

impl Attempt<'_> {
    fn cost_little(&self) -> bool {
        let searches_for_others =
            matches!(self.payload, Payload::TorrentFile(_) | Payload::WebVideo(_));
        let kept_what_it_loaded =
            self.loaded <= self.gained.saturating_mul(2).saturating_add(SMALL_LOSS);

        kept_what_it_loaded && !searches_for_others && self.error.is_out_of_reach()
    }
}
