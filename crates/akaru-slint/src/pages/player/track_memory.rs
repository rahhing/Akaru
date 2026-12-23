//! Saved intent is metadata, never an mpv track number, index, filename or URI.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{SeriesTracks, TrackSignature};
use akaru_player::{
    PlayerCommand, PlayerSnapshot, TrackTarget,
    tracks::{Track, TrackId, TrackKind, language_matches},
};

use super::PlayerController;

fn normalized(value: Option<&str>) -> Option<String> {
    let v = value?.trim();
    (!v.is_empty() && v.len() <= 160 && !v.contains(['/', '\\']) && !v.contains("://"))
        .then(|| v.to_lowercase())
}

fn signature(track: &Track) -> Option<TrackSignature> {
    let language = normalized(track.language.as_deref())
        .filter(|s| !matches!(s.as_str(), "und" | "unknown" | "zxx"));
    let title = track.title.as_deref().and_then(|raw| {
        let title = raw.trim();
        // mpv can present the external filename as its track title. Neither
        // filenames nor slashed labels belong in the persisted preference,
        // but discarding a role such as "English / Commentary" would make
        // it eligible as normal dialogue in the next episode.
        let filename = track.is_external
            && title.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "srt" | "ssa" | "ass" | "sub" | "idx" | "vtt" | "sup"
                )
            });
        if filename || title.contains(['/', '\\']) {
            return role(Some(&title.to_ascii_lowercase())).map(str::to_owned);
        }
        normalized(Some(title))
    });
    if language.is_none() && title.is_none() {
        return None;
    }
    Some(TrackSignature {
        language,
        title,
        forced: track.is_forced,
        hearing_impaired: track.hearing_impaired,
        channels: track.channels,
    })
}

fn role(title: Option<&str>) -> Option<&'static str> {
    let title = title?;
    if title.contains("commentary") {
        Some("commentary")
    } else if title.contains("description") || title.contains("descriptive") {
        Some("audio description")
    } else if title.contains("signs") || title.contains("songs") {
        Some("signs & songs")
    } else if title.contains("sdh") || title.contains("closed captions") {
        Some("sdh")
    } else {
        None
    }
}

fn best(tracks: &[Track], kind: TrackKind, saved: &TrackSignature) -> Option<TrackTarget> {
    let mut ranked = None;
    for track in tracks.iter().filter(|t| t.kind == kind && !t.is_album_art) {
        let Some(candidate) = signature(track) else {
            continue;
        };
        let same_title = saved.title.is_some() && saved.title == candidate.title;
        if saved.forced != candidate.forced
            || saved.hearing_impaired != candidate.hearing_impaired
            || role(saved.title.as_deref()) != role(candidate.title.as_deref())
            || !saved.language.as_deref().map_or(same_title, |wanted| {
                language_matches(candidate.language.as_deref(), wanted)
            })
        {
            continue;
        }
        // Preserve the explicitly chosen region/script over a generic
        // repeated title ("Main", "Full", ...). Plain ISO aliases still tie.
        let specific = saved
            .language
            .as_deref()
            .is_some_and(|lang| lang.contains(['-', '_']));
        let score = (
            specific && saved.language == candidate.language,
            same_title,
            saved.language == candidate.language,
            saved.channels == candidate.channels,
            track.is_default,
        );
        match ranked {
            Some((high, _)) if high > score => (),
            // Don't pick a random dub or subtitle style on a metadata tie.
            Some((high, _)) if high == score => ranked = Some((score, None)),
            _ => ranked = Some((score, Some(TrackTarget::Track(track.id)))),
        }
    }
    ranked.and_then(|(_, target)| target)
}

fn selected(tracks: &[Track], kind: TrackKind) -> Option<&Track> {
    tracks.iter().find(|t| t.kind == kind && t.is_selected)
}

#[derive(Default)]
pub(super) struct Memory {
    pub(super) saved: Option<SeriesTracks>,
    attempted: Option<Arc<[Track]>>,
    resolved: [bool; 2],
    cycling: [Option<(Option<TrackId>, Instant)>; 2],
}

const KINDS: [TrackKind; 2] = [TrackKind::Audio, TrackKind::Subtitle];

impl Memory {
    pub(super) fn load(playback: &super::Prepared) -> Self {
        Self {
            saved: playback
                .shader_preferences()
                .and_then(|scope| scope.tracks().ok())
                .flatten(),
            ..Default::default()
        }
    }

    pub(super) fn cycle(&mut self, snapshot: &PlayerSnapshot, kind: TrackKind) {
        if self.saved.is_some() {
            let slot = usize::from(kind == TrackKind::Subtitle);
            self.resolved[slot] = true;
            self.cycling[slot] = Some((
                selected(&snapshot.tracks, kind).map(|t| t.id),
                Instant::now(),
            ));
        }
    }

    fn choice(
        &mut self,
        kind: TrackKind,
        target: TrackTarget,
        snapshot: &PlayerSnapshot,
    ) -> Option<SeriesTracks> {
        let mut saved = self.saved.clone()?;
        let slot = usize::from(kind == TrackKind::Subtitle);
        self.resolved[slot] = true;
        self.cycling[slot] = None;
        let choice = match target {
            TrackTarget::Track(id) => signature(snapshot.track(id, kind)?),
            TrackTarget::Off if kind == TrackKind::Subtitle => None,
            _ => return None,
        };
        if kind == TrackKind::Audio {
            saved.audio = choice;
        } else {
            saved.subtitles = choice;
            saved.subtitles_off = target == TrackTarget::Off;
        }
        Some(saved)
    }
}

impl PlayerController {
    fn save_tracks(&self, tracks: Option<SeriesTracks>) {
        let playback = self.playback.borrow();
        let Some(scope) = playback.shader_preferences() else {
            return;
        };
        match scope.set_tracks(tracks.clone()) {
            Ok(()) => self.track_memory.borrow_mut().saved = tracks,
            Err(error) => self.ctx.toast(&crate::text::explain(&error)),
        }
    }

    pub(super) fn toggle_tracks(&self) {
        let snapshot = self.session.snapshot();
        if self.track_memory.borrow().saved.is_some() {
            self.save_tracks(None);
        } else {
            if snapshot.tracks.is_empty() || snapshot.phase != super::PlaybackPhase::Ready {
                self.ctx.toast("Wait for the tracks to load.");
                return;
            }
            let sub = selected(&snapshot.tracks, TrackKind::Subtitle);
            self.save_tracks(Some(SeriesTracks {
                audio: selected(&snapshot.tracks, TrackKind::Audio).and_then(signature),
                subtitles: sub.and_then(signature),
                subtitles_off: sub.is_none()
                    && snapshot.tracks_of(TrackKind::Subtitle).next().is_some(),
            }));
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            use slint::ComponentHandle;
            self.sync_preferences(&ui.global::<super::VideoData>());
        }
    }

    pub(super) fn remember_choice(
        &self,
        kind: TrackKind,
        target: TrackTarget,
        snapshot: &PlayerSnapshot,
    ) {
        let choice = self
            .track_memory
            .borrow_mut()
            .choice(kind, target, snapshot);
        if let Some(choice) = choice {
            self.save_tracks(Some(choice));
        }
    }

    pub(super) fn restore_tracks(&self, snapshot: &PlayerSnapshot) {
        let mut memory = self.track_memory.borrow_mut();
        if memory.saved.is_none()
            || memory
                .attempted
                .as_ref()
                .is_some_and(|last| Arc::ptr_eq(last, &snapshot.tracks))
        {
            return;
        }
        memory.attempted = Some(snapshot.tracks.clone());
        for (i, kind) in KINDS.into_iter().enumerate() {
            if let Some((before, start)) = memory.cycling[i] {
                let current = selected(&snapshot.tracks, kind).map(|t| t.id);
                if start.elapsed() > Duration::from_secs(2) {
                    memory.cycling[i] = None;
                } else if before != current {
                    drop(memory);
                    self.remember_choice(
                        kind,
                        current.map_or(TrackTarget::Off, TrackTarget::Track),
                        snapshot,
                    );
                    memory = self.track_memory.borrow_mut();
                }
            }
            if memory.resolved[i] {
                continue;
            }
            let Some(saved) = memory.saved.as_ref() else {
                return;
            };
            let target = match kind {
                TrackKind::Audio => saved
                    .audio
                    .as_ref()
                    .and_then(|s| best(&snapshot.tracks, kind, s)),
                TrackKind::Subtitle
                    if saved.subtitles_off && snapshot.tracks_of(kind).next().is_some() =>
                {
                    Some(TrackTarget::Off)
                }
                TrackKind::Subtitle => saved
                    .subtitles
                    .as_ref()
                    .and_then(|s| best(&snapshot.tracks, kind, s)),
                _ => None,
            };
            if let Some(target) = target {
                memory.resolved[i] = true;
                self.send(PlayerCommand::SelectTrack { kind, target });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(id: i64, kind: TrackKind, language: &str, title: Option<&str>) -> Track {
        Track {
            id: TrackId(id),
            demux_index: None,
            kind,
            title: title.map(str::to_owned),
            language: Some(language.to_owned()),
            codec: None,
            is_default: false,
            is_forced: false,
            is_external: false,
            is_selected: false,
            hearing_impaired: false,
            is_album_art: false,
            external_uri: None,
            channels: None,
            width: None,
            height: None,
            frame_rate: None,
        }
    }

    #[test]
    fn language_and_role_win_over_reused_ids_and_shuffled_tracks() {
        let kind = TrackKind::Audio;
        let saved = signature(&track(1, kind, "jpn", Some("Main"))).unwrap();
        let mut episode = [
            track(1, kind, "en", None),
            track(2, kind, "ja", Some("Commentary")),
            track(4, kind, "ja", Some("Main")),
        ];
        for _ in 0..3 {
            episode.rotate_left(1);
            assert_eq!(
                best(&episode, kind, &saved),
                Some(TrackTarget::Track(TrackId(4)))
            );
        }
        assert_eq!(best(&episode[..2], kind, &saved), None);
    }

    #[test]
    fn slashed_roles_and_external_filenames_do_not_become_dialogue_preferences() {
        let kind = TrackKind::Subtitle;
        let wanted = signature(&track(1, kind, "eng", Some("Dialogue"))).unwrap();
        for title in ["English / Signs & Songs", "SDH / FX", "English/Commentary"] {
            let other = track(2, kind, "en", Some(title));
            assert_eq!(best(&[other], kind, &wanted), None);
        }
        let mut external = track(2, kind, "en", Some("Private.Show.Episode.02.ass"));
        external.is_external = true;
        assert!(signature(&external).unwrap().title.is_none());
        external.title = Some("Private.Show.SDH.srt".into());
        assert_eq!(signature(&external).unwrap().title.as_deref(), Some("sdh"));
    }

    #[test]
    fn region_specific_language_beats_same_title_in_another_region() {
        let kind = TrackKind::Audio;
        let saved = signature(&track(1, kind, "pt-BR", Some("Main"))).unwrap();
        let other = track(1, kind, "pt-PT", Some("Main"));
        let exact = track(2, kind, "pt-BR", Some("Brazilian dub"));
        assert_eq!(
            best(&[other, exact], kind, &saved),
            Some(TrackTarget::Track(TrackId(2)))
        );
    }

    #[test]
    fn subtitles_do_not_swap_full_dialogue_for_signs_or_forced_captions() {
        let kind = TrackKind::Subtitle;
        let wanted = signature(&track(1, kind, "eng", Some("Dialogue"))).unwrap();
        let mut forced = track(1, kind, "en", Some("Dialogue"));
        forced.is_forced = true;
        let signs = track(2, kind, "en", Some("Signs & Songs"));
        let slashed = track(3, kind, "en", Some("Signs/Songs"));
        assert_eq!(best(&[forced, signs, slashed], kind, &wanted), None);
        let a = track(3, kind, "en", None);
        let b = track(4, kind, "en", None);
        assert_eq!(best(&[a, b], kind, &wanted), None);
        assert_eq!(
            signature(&track(1, kind, "und", Some("/private/file.srt"))),
            None
        );
    }
}
