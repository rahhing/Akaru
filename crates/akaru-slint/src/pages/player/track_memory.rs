use std::time::{Duration, Instant};

use akaru_app::{SeriesTracks, TitleShaderPreferences, settings::PlayerSettings};
use akaru_player::{
    PlayerCommand, PlayerSnapshot, TrackTarget,
    tracks::{Track, TrackId, TrackKind, TrackPlan, select_tracks, signature},
};

use super::{PlaybackPhase, PlayerController, Prepared};

const CYCLE_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
struct Cycled {
    kind: TrackKind,
    before: Option<TrackId>,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Memory {
    saved: SeriesTracks,
    cycled: Vec<Cycled>,
}

fn selected(tracks: &[Track], kind: TrackKind) -> Option<TrackId> {
    tracks
        .iter()
        .find(|track| track.kind == kind && track.is_selected)
        .map(|track| track.id)
}

fn with_choice(
    mut saved: SeriesTracks,
    kind: TrackKind,
    target: TrackTarget,
    tracks: &[Track],
) -> SeriesTracks {
    let chosen = match target {
        TrackTarget::Track(id) => signature(tracks, id, kind),
        TrackTarget::Auto | TrackTarget::Off => None,
    };

    match kind {
        TrackKind::Audio => saved.audio = chosen,
        TrackKind::Subtitle => {
            saved.subtitles = chosen;
            saved.subtitles_off = target == TrackTarget::Off;
        }
        TrackKind::Video => {}
    }
    saved
}

impl Memory {
    fn load(scope: Option<&TitleShaderPreferences>) -> Self {
        Self {
            saved: scope
                .and_then(|scope| scope.tracks().ok())
                .flatten()
                .unwrap_or_default(),
            cycled: Vec::new(),
        }
    }

    pub(super) fn has_choice(&self) -> bool {
        self.saved != SeriesTracks::default()
    }

    pub(super) fn cycle(&mut self, snapshot: &PlayerSnapshot, kind: TrackKind) {
        self.cycled.retain(|cycled| cycled.kind != kind);
        self.cycled.push(Cycled {
            kind,
            before: selected(&snapshot.tracks, kind),
            at: Instant::now(),
        });
    }

    fn cycled_to(&mut self, tracks: &[Track]) -> Vec<(TrackKind, TrackTarget)> {
        self.cycled
            .retain(|cycled| cycled.at.elapsed() < CYCLE_WAIT);

        let (changed, waiting) = self
            .cycled
            .iter()
            .partition::<Vec<_>, _>(|cycled| selected(tracks, cycled.kind) != cycled.before);

        self.cycled = waiting;
        changed
            .into_iter()
            .map(|cycled| {
                let target =
                    selected(tracks, cycled.kind).map_or(TrackTarget::Off, TrackTarget::Track);

                (cycled.kind, target)
            })
            .collect()
    }
}

impl PlayerController {
    fn player_settings(&self) -> PlayerSettings {
        self.ctx
            .app
            .settings()
            .map(|settings| settings.player)
            .unwrap_or_default()
    }

    fn track_plan(&self, playback: &Prepared) -> TrackPlan {
        TrackPlan {
            preferences: playback.track_preferences(&self.player_settings()),
            remembered: self.track_memory.borrow().saved.clone(),
        }
    }

    pub(super) fn recall_tracks(&self, playback: &Prepared) -> TrackPlan {
        self.track_memory
            .replace(Memory::load(playback.shader_preferences()));
        self.track_plan(playback)
    }

    fn save_tracks(&self, tracks: SeriesTracks) {
        let playback = self.playback.borrow();
        let kept = playback.shader_preferences().map_or(Ok(()), |scope| {
            scope.set_tracks((tracks != SeriesTracks::default()).then(|| tracks.clone()))
        });

        if let Err(error) = kept {
            self.ctx.toast(&crate::text::explain(&error));
        }
        self.track_memory.borrow_mut().saved = tracks;
    }

    pub(super) fn remember_choice(
        &self,
        kind: TrackKind,
        target: TrackTarget,
        snapshot: &PlayerSnapshot,
    ) {
        let saved = self.track_memory.borrow().saved.clone();

        self.save_tracks(with_choice(saved, kind, target, &snapshot.tracks));
    }

    pub(super) fn remember_cycled_tracks(&self, snapshot: &PlayerSnapshot) {
        let cycled = self.track_memory.borrow_mut().cycled_to(&snapshot.tracks);

        for (kind, target) in cycled {
            self.remember_choice(kind, target, snapshot);
        }
    }

    pub(super) fn forget_tracks(&self) {
        let snapshot = self.session.snapshot();

        self.save_tracks(SeriesTracks::default());
        if snapshot.phase == PlaybackPhase::Ready {
            let plan = self.track_plan(&self.playback.borrow());

            self.send(PlayerCommand::ApplyTrackSelection(select_tracks(
                &snapshot.tracks,
                &plan,
            )));
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            use slint::ComponentHandle;

            self.sync_preferences(&ui.global::<super::VideoData>());
        }
    }
}
