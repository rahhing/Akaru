use std::{
    cell::RefCell,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akaru_discord::{Activity, ActivityKind, CLIENT_ID, Endpoint, Presence, PublicImage};
use tokio::runtime::Handle;

const TIMESTAMP_TOLERANCE: i64 = 3;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

pub struct NowPlaying<'a> {
    pub kind: ActivityKind,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
    pub artwork: Option<&'a str>,
}

pub struct DiscordPresence {
    runtime: Handle,
    presence: RefCell<Option<Presence>>,
    shown: RefCell<Option<Activity>>,
}

impl DiscordPresence {
    pub fn new(runtime: Handle) -> Self {
        Self {
            runtime,
            presence: RefCell::new(None),
            shown: RefCell::new(None),
        }
    }

    pub fn enable(&self, enabled: bool) {
        let mut presence = self.presence.borrow_mut();

        if enabled && presence.is_none() {
            let started = Presence::start(&self.runtime, CLIENT_ID, Endpoint::discover());

            started.set(self.shown.borrow().clone());
            *presence = Some(started);
        } else if !enabled && let Some(stopped) = presence.take() {
            self.runtime.spawn(stopped.stop());
        }
    }

    pub fn show(&self, playing: Option<NowPlaying<'_>>) {
        let activity = playing.map(|playing| activity(&playing, unix_now()));
        let mut shown = self.shown.borrow_mut();

        if same(shown.as_ref(), activity.as_ref()) {
            return;
        }

        shown.clone_from(&activity);

        if let Some(presence) = self.presence.borrow().as_ref() {
            presence.set(activity);
        }
    }

    pub fn clear(&self) {
        self.show(None);
    }

    pub fn shutdown(&self) {
        if let Some(presence) = self.presence.borrow_mut().take() {
            let runtime = self.runtime.clone();
            let _ = std::thread::spawn(move || {
                runtime.block_on(async {
                    let _ = tokio::time::timeout(SHUTDOWN_GRACE, presence.stop()).await;
                });
            })
            .join();
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn activity(playing: &NowPlaying<'_>, now: i64) -> Activity {
    let mut activity = Activity::new(playing.kind, playing.title);

    activity.state = match (playing.paused, playing.subtitle) {
        (true, Some(subtitle)) => Some(format!("Paused · {subtitle}")),
        (true, None) => Some("Paused".into()),
        (false, subtitle) => subtitle.map(ToOwned::to_owned),
    };

    if !playing.paused {
        let started = now - playing.position.as_secs() as i64;

        activity.started_at = Some(started);
        activity.ends_at = playing
            .duration
            .filter(|duration| !duration.is_zero())
            .map(|duration| started + duration.as_secs() as i64);
    }

    activity.image = playing.artwork.and_then(PublicImage::new);
    activity.image_text = activity.image.is_some().then(|| playing.title.to_owned());
    activity
}

fn same(shown: Option<&Activity>, next: Option<&Activity>) -> bool {
    match (shown, next) {
        (None, None) => true,
        (Some(shown), Some(next)) => {
            let close = |a: Option<i64>, b: Option<i64>| match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() <= TIMESTAMP_TOLERANCE,
                (a, b) => a == b,
            };

            shown.kind == next.kind
                && shown.details == next.details
                && shown.state == next.state
                && shown.image == next.image
                && close(shown.started_at, next.started_at)
                && close(shown.ends_at, next.ends_at)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use akaru_discord::ActivityKind;

    use super::{NowPlaying, activity, same};

    fn playing(position: u64, paused: bool) -> NowPlaying<'static> {
        NowPlaying {
            kind: ActivityKind::Watching,
            title: "Frieren",
            subtitle: Some("Episode 9"),
            position: Duration::from_secs(position),
            duration: Some(Duration::from_secs(1440)),
            paused,
            artwork: Some("https://plex.example.org/thumb?X-Plex-Token=secret"),
        }
    }

    #[test]
    fn playback_ticks_do_not_resend_the_activity_but_a_seek_does() {
        let first = activity(&playing(100, false), 10_000);
        let tick = activity(&playing(101, false), 10_001);
        let seek = activity(&playing(600, false), 10_002);

        assert!(same(Some(&first), Some(&tick)));
        assert!(!same(Some(&first), Some(&seek)));
        assert_eq!(first.started_at, Some(9_900));
        assert_eq!(first.ends_at, Some(11_340));
    }

    #[test]
    fn a_paused_activity_has_no_clock_and_private_artwork_never_leaves() {
        let paused = activity(&playing(100, true), 10_000);

        assert_eq!(paused.state.as_deref(), Some("Paused · Episode 9"));
        assert_eq!(paused.started_at, None);
        assert_eq!(paused.image, None);
    }
}
