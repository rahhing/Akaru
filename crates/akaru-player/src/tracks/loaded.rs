use super::{Track, TrackChoice, TrackKind, TrackPlan, TrackSelection, select_tracks};
use crate::{command::PlayerCommand, media::ExternalSubtitle};

pub(crate) struct LoadedTracks {
    plan: TrackPlan,
    ready: bool,
    audio_decided: bool,
    subtitle_decided: bool,
    considered: Vec<Track>,
    first: TrackSelection,
}

impl LoadedTracks {
    pub(crate) fn new(plan: TrackPlan, side_files: &[ExternalSubtitle]) -> Self {
        Self {
            plan,
            ready: false,
            audio_decided: false,
            subtitle_decided: side_files.iter().any(|subtitle| subtitle.shown),
            considered: Vec::new(),
            first: TrackSelection::KEEP,
        }
    }

    pub(crate) fn file_opened(&mut self) {
        self.ready = true;
        self.considered.clear();
    }

    pub(crate) fn heed(&mut self, command: &PlayerCommand) {
        match command {
            PlayerCommand::SelectTrack { kind, .. } | PlayerCommand::CycleTrack(kind) => match kind
            {
                TrackKind::Audio => self.audio_decided = true,
                TrackKind::Subtitle => self.subtitle_decided = true,
                TrackKind::Video => {}
            },
            PlayerCommand::ApplyTrackSelection(_) => {
                self.audio_decided = true;
                self.subtitle_decided = true;
            }
            _ => {}
        }
    }

    pub(crate) fn first_selection(&mut self, tracks: &[Track]) -> Option<TrackSelection> {
        let wanted = select_tracks(tracks, &self.plan);
        let unless = |decided: bool, choice| {
            if decided { TrackChoice::Keep } else { choice }
        };

        self.first = TrackSelection {
            audio: unless(self.audio_decided, wanted.audio),
            subtitle: unless(self.subtitle_decided, wanted.subtitle),
        };

        (self.first != TrackSelection::KEEP).then_some(self.first)
    }

    pub(crate) fn selection(&mut self, tracks: &[Track]) -> Option<TrackSelection> {
        let settled = self.audio_decided && self.subtitle_decided;

        if !self.ready || settled || tracks.is_empty() || self.has_considered(tracks) {
            return None;
        }

        self.considered = tracks.to_vec();

        let wanted = select_tracks(tracks, &self.plan);
        let changed = |choice, kind, first, decided: bool| {
            let selected = tracks
                .iter()
                .find(|track| track.kind == kind && track.is_selected)
                .map(|track| track.id);
            let already = match choice {
                TrackChoice::Keep => true,
                TrackChoice::Off => selected.is_none(),
                TrackChoice::Select(id) => selected == Some(id),
            };

            if decided || already || choice == first {
                TrackChoice::Keep
            } else {
                choice
            }
        };

        let selection = TrackSelection {
            audio: changed(
                wanted.audio,
                TrackKind::Audio,
                self.first.audio,
                self.audio_decided,
            ),
            subtitle: changed(
                wanted.subtitle,
                TrackKind::Subtitle,
                self.first.subtitle,
                self.subtitle_decided,
            ),
        };

        (selection != TrackSelection::KEEP).then_some(selection)
    }

    fn has_considered(&self, tracks: &[Track]) -> bool {
        self.considered.len() == tracks.len()
            && self.considered.iter().zip(tracks).all(|(before, now)| {
                (before.id, before.kind, &before.language, &before.title)
                    == (now.id, now.kind, &now.language, &now.title)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::TrackTarget,
        tracks::{TrackId, TrackPreferences},
    };

    fn track(id: i64, kind: TrackKind, language: &str, selected: bool) -> Track {
        Track {
            id: TrackId(id),
            demux_index: None,
            kind,
            title: None,
            language: Some(language.to_owned()),
            codec: None,
            is_default: false,
            is_forced: false,
            is_external: false,
            is_selected: selected,
            hearing_impaired: false,
            is_album_art: false,
            external_uri: None,
            channels: None,
            width: None,
            height: None,
            frame_rate: None,
            rotation: 0,
        }
    }

    fn english() -> TrackPlan {
        TrackPlan {
            preferences: TrackPreferences {
                audio_languages: vec!["en".into()],
                subtitle_languages: vec!["en".into()],
                ..TrackPreferences::default()
            },
            ..TrackPlan::default()
        }
    }

    fn episode() -> Vec<Track> {
        vec![
            track(1, TrackKind::Audio, "ja", true),
            track(2, TrackKind::Audio, "en", false),
            track(1, TrackKind::Subtitle, "en", true),
        ]
    }

    #[test]
    fn only_what_differs_is_changed_and_only_once() {
        let mut loaded = LoadedTracks::new(english(), &[]);
        let mut tracks = episode();

        assert_eq!(loaded.selection(&tracks), None);

        loaded.file_opened();

        let first = loaded.selection(&tracks);

        tracks[0].is_selected = false;
        tracks[1].is_selected = true;

        assert_eq!(
            first,
            Some(TrackSelection {
                audio: TrackChoice::Select(TrackId(2)),
                subtitle: TrackChoice::Keep,
            })
        );
        assert_eq!(loaded.selection(&tracks), None);
    }

    #[test]
    fn what_was_chosen_before_the_start_is_not_chosen_again() {
        let mut loaded = LoadedTracks::new(english(), &[]);
        let mut tracks = episode();

        for track in &mut tracks {
            track.is_selected = false;
        }

        let first = loaded.first_selection(&tracks);

        loaded.file_opened();

        assert_eq!(
            first,
            Some(TrackSelection {
                audio: TrackChoice::Select(TrackId(2)),
                subtitle: TrackChoice::Select(TrackId(1)),
            })
        );
        assert_eq!(loaded.selection(&tracks), None);
    }

    #[test]
    fn a_subtitle_that_arrives_later_is_still_considered() {
        let mut loaded = LoadedTracks::new(english(), &[]);
        let mut tracks = episode();

        let late = tracks.pop().unwrap();

        loaded.file_opened();

        assert!(loaded.selection(&tracks).is_some());

        tracks[0].is_selected = false;
        tracks[1].is_selected = true;
        tracks.push(Track {
            is_selected: false,
            ..late
        });

        assert_eq!(
            loaded.selection(&tracks),
            Some(TrackSelection {
                audio: TrackChoice::Keep,
                subtitle: TrackChoice::Select(TrackId(1)),
            })
        );
    }

    #[test]
    fn what_the_viewer_picks_is_never_taken_back() {
        let mut loaded = LoadedTracks::new(english(), &[]);
        let mut tracks = episode();

        loaded.file_opened();
        loaded.heed(&PlayerCommand::SelectTrack {
            kind: TrackKind::Audio,
            target: TrackTarget::Track(TrackId(1)),
        });
        loaded.heed(&PlayerCommand::CycleTrack(TrackKind::Subtitle));
        tracks[2].is_selected = false;
        tracks.push(track(2, TrackKind::Subtitle, "en", false));

        assert_eq!(loaded.selection(&tracks), None);
    }

    #[test]
    fn a_subtitle_that_was_asked_for_with_the_file_stays() {
        let asked = ExternalSubtitle {
            uri: "signs.ass".into(),
            title: None,
            language: Some("fr".into()),
            shown: true,
        };
        let mut loaded = LoadedTracks::new(english(), &[asked]);
        let mut tracks = episode();

        tracks[2] = track(1, TrackKind::Subtitle, "fr", true);
        tracks.push(track(2, TrackKind::Subtitle, "en", false));
        loaded.file_opened();

        assert_eq!(
            loaded.selection(&tracks).map(|chosen| chosen.subtitle),
            Some(TrackChoice::Keep)
        );
    }
}
