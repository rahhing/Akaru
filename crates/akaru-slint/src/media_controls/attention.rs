use super::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Gone,
    GoneForNow,
    Quieter,
    Back,
    Unplugged,
}

#[derive(Debug, Default)]
pub struct Attention {
    playing: bool,
    interrupted: bool,
}

impl Attention {
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        self.interrupted &= !playing;
    }

    pub fn is_interrupted(&self) -> bool {
        self.interrupted
    }

    pub fn decided_by_hand(&mut self) {
        self.interrupted = false;
    }

    pub fn hear(&mut self, sound: Sound) -> Option<Command> {
        match sound {
            Sound::Gone | Sound::Unplugged => {
                self.interrupted = false;
                self.playing.then_some(Command::Pause)
            }
            Sound::GoneForNow | Sound::Quieter => {
                self.interrupted |= self.playing;
                self.playing.then_some(Command::Pause)
            }
            Sound::Back => std::mem::take(&mut self.interrupted).then_some(Command::Play),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing() -> Attention {
        let mut attention = Attention::default();

        attention.set_playing(true);
        attention
    }

    fn interrupted() -> Attention {
        let mut attention = playing();

        assert!(matches!(
            attention.hear(Sound::GoneForNow),
            Some(Command::Pause)
        ));

        attention.set_playing(false);
        attention
    }

    #[test]
    fn a_call_pauses_and_the_sound_goes_on_after_it() {
        let mut attention = interrupted();

        assert!(attention.is_interrupted());
        assert!(matches!(attention.hear(Sound::Back), Some(Command::Play)));
        assert!(attention.hear(Sound::Back).is_none());
    }

    #[test]
    fn another_player_pauses_for_good() {
        let mut attention = playing();

        assert!(matches!(attention.hear(Sound::Gone), Some(Command::Pause)));

        attention.set_playing(false);

        assert!(attention.hear(Sound::Back).is_none());
    }

    #[test]
    fn what_was_paused_before_a_call_stays_paused() {
        let mut attention = Attention::default();

        assert!(attention.hear(Sound::GoneForNow).is_none());
        assert!(attention.hear(Sound::Back).is_none());
    }

    #[test]
    fn headphones_pulled_out_during_a_call_keep_the_room_quiet() {
        let mut attention = interrupted();

        assert!(attention.hear(Sound::Unplugged).is_none());
        assert!(attention.hear(Sound::Back).is_none());
    }

    #[test]
    fn a_button_pressed_during_a_call_decides() {
        let mut paused = interrupted();
        let mut played = interrupted();

        paused.decided_by_hand();
        played.set_playing(true);

        assert!(paused.hear(Sound::Back).is_none());
        assert!(played.hear(Sound::Back).is_none());
    }

    #[test]
    fn a_voice_waits_while_a_short_sound_is_heard() {
        let mut attention = playing();

        assert!(matches!(
            attention.hear(Sound::Quieter),
            Some(Command::Pause)
        ));

        attention.set_playing(false);

        assert!(matches!(attention.hear(Sound::Back), Some(Command::Play)));
    }
}
