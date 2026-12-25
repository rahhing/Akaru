use std::collections::HashMap;

use parking_lot::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Spoke,
    Refused,
}

#[derive(Debug, Default)]
pub struct TriedVoices(Mutex<HashMap<String, Answer>>);

impl TriedVoices {
    pub fn refused(&self, voice: &str) -> bool {
        self.0.lock().get(voice) == Some(&Answer::Refused)
    }

    pub(super) fn has_spoken(&self, voice: &str) -> bool {
        self.0.lock().get(voice) == Some(&Answer::Spoke)
    }

    pub(super) fn spoke(&self, voice: &str) {
        self.0.lock().insert(voice.to_owned(), Answer::Spoke);
    }

    pub(super) fn refuse(&self, voice: &str) {
        self.0.lock().insert(voice.to_owned(), Answer::Refused);
    }
}
