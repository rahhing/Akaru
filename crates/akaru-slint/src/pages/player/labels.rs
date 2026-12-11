use akaru_app::{EpisodeRef, SeriesEpisode};
use akaru_player::{PlayerSnapshot, tracks::TrackKind};

use crate::pages::player::Prepared;

pub(super) fn audio(playback: &Prepared, snapshot: &PlayerSnapshot) -> bool {
    if let Some(remote) = &playback.remote {
        let session = remote.session();

        if session.is_audio() || session.episode().is_some() {
            return session.is_audio();
        }
    }

    snapshot.tracks_of(TrackKind::Audio).next().is_some()
        && !snapshot
            .tracks_of(TrackKind::Video)
            .any(|track| !track.is_album_art)
}

fn audio_metadata(
    playback: &Prepared,
    snapshot: &PlayerSnapshot,
) -> (String, Option<String>, Option<String>) {
    let tags = &snapshot.tags;
    let title = tags
        .title
        .clone()
        .unwrap_or_else(|| playback_title(playback).to_owned());
    let artist = tags.artist.clone().or_else(|| {
        playback
            .remote
            .as_ref()?
            .session()
            .audio_artist()
            .map(str::to_owned)
    });

    (title, artist, tags.album.clone())
}

pub(super) fn track_labels(
    playback: &Prepared,
    snapshot: &PlayerSnapshot,
    audio: bool,
) -> (String, Option<String>, Option<String>) {
    if audio {
        return audio_metadata(playback, snapshot);
    }

    let title = playback_title(playback).to_owned();
    let remote_episode = playback
        .remote
        .as_ref()
        .and_then(|remote| remote.session().episode());
    let local_episode = playback.tracking.as_ref().and_then(|tracking| {
        let EpisodeRef::Main { number } = tracking.identity().episode else {
            return None;
        };

        Some(SeriesEpisode {
            series: Some(playback.series.clone()),
            season: None,
            number: Some(number),
        })
    });

    let Some(episode) = remote_episode.or(local_episode.as_ref()) else {
        return (title, None, None);
    };
    let series = episode.series.as_deref().unwrap_or(&playback.series);
    let number = match (episode.season, episode.number) {
        (Some(season), Some(number)) => Some(format!("S{season:02}E{number:02}")),
        (None, Some(number)) => Some(format!("Episode {number}")),
        _ => None,
    };
    let artist = number.map_or_else(
        || series.to_owned(),
        |number| format!("{series} · {number}"),
    );

    (title, Some(artist), Some(series.to_owned()))
}

pub(super) fn playback_title(playback: &Prepared) -> &str {
    if playback.episode.is_empty() {
        &playback.series
    } else {
        &playback.episode
    }
}
