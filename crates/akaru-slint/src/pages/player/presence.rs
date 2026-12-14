use akaru_app::TitleKey;
use akaru_discord::ActivityKind;
use akaru_player::{PlaybackPhase, PlayerSnapshot};

use super::labels::{audio, track_labels};
use crate::{
    pages::player::{PlayerController, Prepared, Remote},
    presence::NowPlaying,
};

impl PlayerController {
    pub(super) fn show_presence(&self, playback: &Prepared, snapshot: &PlayerSnapshot) {
        if playback.trailer.is_some() {
            self.ctx.presence.clear();
            return;
        }
        if snapshot.phase != PlaybackPhase::Ready {
            return;
        }

        let audio = audio(playback, snapshot);
        let (title, subtitle, _) = track_labels(playback, snapshot, audio);
        let artwork = self.public_artwork(playback);

        self.ctx.presence.show(Some(NowPlaying {
            kind: if audio {
                ActivityKind::Listening
            } else {
                ActivityKind::Watching
            },
            title: &title,
            subtitle: subtitle.as_deref(),
            position: snapshot.position,
            duration: snapshot.duration,
            paused: snapshot.paused,
            artwork: artwork.as_deref(),
        }));
    }

    fn public_artwork(&self, playback: &Prepared) -> Option<String> {
        let key = playback
            .tracking
            .as_ref()
            .map(|tracking| &tracking.identity().title)
            .or_else(|| playback.remote.as_ref().map(Remote::key))?;

        if let Some((cached, artwork)) = self.presence_artwork.borrow().as_ref()
            && cached == key
        {
            return artwork.clone();
        }

        let artwork = match key {
            TitleKey::Server { .. } => None,
            _ => self
                .ctx
                .app
                .title(key)
                .and_then(|view| view.card.artwork.poster),
        };

        *self.presence_artwork.borrow_mut() = Some((key.clone(), artwork.clone()));
        artwork
    }
}
