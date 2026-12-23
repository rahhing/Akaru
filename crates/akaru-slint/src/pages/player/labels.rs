use akaru_app::{EpisodeRef, SeriesEpisode};
use akaru_player::{PlayerSnapshot, tracks::TrackKind};

use crate::{VideoData, pages::player::Prepared};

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
        (Some(season), Some(number)) => Some(format!("S{season} E{number}")),
        (None, Some(number)) => Some(format!("Episode {number}")),
        _ => None,
    };
    let artist = number.map_or_else(
        || series.to_owned(),
        |number| format!("{series} · {number}"),
    );

    (title, Some(artist), Some(series.to_owned()))
}

fn titles<'a>(series: &'a str, episode: &'a str) -> (&'a str, &'a str) {
    if episode.is_empty() {
        (series, "")
    } else {
        (episode, series)
    }
}

pub(super) fn publish_titles(data: &VideoData<'_>, playback: &Prepared) {
    let (title, series) = titles(&playback.series, &playback.episode);

    data.set_series_title(series.into());
    data.set_episode_title(title.into());
}

pub(super) fn playback_title(playback: &Prepared) -> &str {
    titles(&playback.series, &playback.episode).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_shows_its_own_name_and_an_episode_the_name_of_its_series() {
        assert_eq!(titles("Orbit of Ash", ""), ("Orbit of Ash", ""));
        assert_eq!(
            titles("Orbit of Ash", "Second Signal"),
            ("Second Signal", "Orbit of Ash")
        );
    }
}
