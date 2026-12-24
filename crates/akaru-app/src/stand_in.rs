use akaru_trackers::{OAuthTokens, TrackerService};
use akaru_tts::Synthesizer;

use crate::{App, TrackingError, TrackingProfile, TtsServiceError, tts};

const MADE_UP: &str = "stand-in";

impl App {
    pub fn speak_silently_with(&self, voice: Box<dyn Synthesizer>) -> Result<(), TtsServiceError> {
        akaru_player::profile::play_silently();

        *self.tts.engine.lock() = Some(tts::Engine::around(voice)?);

        Ok(())
    }
}

impl TrackingProfile {
    pub fn sign_in_to_every_tracker(&self) -> Result<(), TrackingError> {
        let mut settings = self.settings()?;

        for tracker in [
            &mut settings.mal,
            &mut settings.trakt,
            &mut settings.simkl,
            &mut settings.mdblist,
        ] {
            tracker.client_id = MADE_UP.to_owned();
            tracker.simkl_v1_client_id = MADE_UP.to_owned();
            tracker.playback_enabled = true;
        }
        self.set_settings(&settings)?;

        for service in TrackerService::ALL {
            let tokens = OAuthTokens::new(MADE_UP.into(), None, None)?;

            self.tracker_client(service)?.install_tokens(tokens)?;
        }

        Ok(())
    }
}
