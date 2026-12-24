use akaru_app::{PlaybackIdentity, PresenceMedia, TitleKey};
use akaru_discord::{ActivityKind, PublicImage};
use akaru_player::{PlaybackPhase, PlayerSnapshot};

use super::labels::{audio, track_labels};
use crate::{
    pages::player::{PlayerController, Prepared, Remote},
    presence::NowPlaying,
};

impl PlayerController {
    pub(super) fn show_presence(&self, playback: &Prepared, snapshot: &PlayerSnapshot) {
        if playback.trailer.is_some() || playback.web.is_some() {
            self.ctx.presence.clear();
            return;
        }
        if snapshot.phase != PlaybackPhase::Ready {
            return;
        }

        let audio = audio(playback, snapshot);
        let (title, subtitle, series) = track_labels(playback, snapshot, audio);

        let (details, state) = match series {
            Some(series) if !audio && series != title => {
                let episode = subtitle
                    .as_deref()
                    .and_then(|line| line.strip_prefix(series.as_str()))
                    .map(|rest| rest.trim_start_matches(" · ").trim())
                    .filter(|number| !number.is_empty());
                let state = match episode {
                    Some(number) if !title.is_empty() => format!("{number} · {title}"),
                    Some(number) => number.to_owned(),
                    None => title,
                };

                (series, Some(state))
            }
            _ => (title, subtitle),
        };
        let artwork = if !self.ctx.presence.allows_artwork(&playback.presence) {
            None
        } else {
            self.public_artwork(playback)
        };

        self.ctx.presence.show(Some(NowPlaying {
            media: &playback.presence,
            kind: if audio {
                ActivityKind::Listening
            } else {
                ActivityKind::Watching
            },
            title: &details,
            subtitle: state.as_deref(),
            position: snapshot.position,
            duration: snapshot.duration,
            paused: snapshot.paused,
            artwork: artwork.as_deref(),
        }));
    }

    fn public_artwork(&self, playback: &Prepared) -> Option<String> {
        let identity = playback
            .tracking
            .as_ref()
            .map(|tracking| tracking.identity());
        let key = playback
            .remote
            .as_ref()
            .map(Remote::key)
            .or_else(|| identity.map(|identity| &identity.title))?;
        let anilist = identity.and_then(|identity| identity.anilist);

        if let Some((cached, artwork)) = self.presence_artwork.borrow().as_ref()
            && cached == key
        {
            return artwork.clone();
        }

        let title = identity.map_or(key, |identity| &identity.title);
        let candidates = [anilist.map(TitleKey::AniList), Some(title.clone())];
        let artwork = candidates
            .into_iter()
            .flatten()
            .filter(|candidate| matches!(candidate, TitleKey::AniList(_) | TitleKey::Tmdb(_)))
            .filter_map(|candidate| self.ctx.app.title(&candidate))
            .filter_map(|view| view.card.artwork.poster)
            .find(|poster| PublicImage::new(poster).is_some());

        *self.presence_artwork.borrow_mut() = Some((key.clone(), artwork.clone()));

        if artwork.is_none() {
            self.fetch_public_artwork(
                key.clone(),
                identity.cloned(),
                playback.presence.as_ref().clone(),
            );
        }

        artwork
    }

    fn fetch_public_artwork(
        &self,
        key: TitleKey,
        identity: Option<PlaybackIdentity>,
        media: PresenceMedia,
    ) {
        let app = self.ctx.app.clone();
        let weak = self.me.clone();
        let wanted = key.clone();
        #[cfg(test)]
        let pending = self.ctx.presence.test_poster.take();

        self.ctx.spawn(
            async move {
                #[cfg(test)]
                if let Some(pending) = pending {
                    return pending.await.ok();
                }

                app.public_poster(&key, identity.as_ref()).await
            },
            move |poster| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };
                let Some(poster) = poster.filter(|poster| PublicImage::new(poster).is_some())
                else {
                    return;
                };
                let current = controller
                    .presence_artwork
                    .borrow()
                    .as_ref()
                    .is_some_and(|(cached, _)| *cached == wanted);

                if current && !controller.ctx.presence.hidden(&media) {
                    *controller.presence_artwork.borrow_mut() =
                        Some((wanted, Some(poster.clone())));
                    controller.ctx.presence.attach_artwork(&media, &poster);
                }
            },
        );
    }
}
