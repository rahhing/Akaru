use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use akaru_app::{PresenceMedia, PrivateMedia};
use akaru_discord::{
    Activity, ActivityKind, Button, CLIENT_ID, Endpoint, Presence, PublicImage, StatusDisplay,
};
use tokio::runtime::Handle;

mod privacy;

const TIMESTAMP_TOLERANCE: i64 = 3;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
const PLAYBACK_PRECEDENCE: Duration = Duration::from_secs(15);
const PROGRESS_STEP: i32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingKind {
    #[default]
    Book,
    LightNovel,
    WebNovel,
    Manga,
}

impl ReadingKind {
    fn label(self) -> &'static str {
        match self {
            Self::Book => "Book",
            Self::LightNovel => "Light novel",
            Self::WebNovel => "Web novel",
            Self::Manga => "Manga",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadingContext {
    pub media: PresenceMedia,
    pub kind: ReadingKind,
    pub work: Option<String>,
    pub part: Option<String>,
    pub artwork: Option<String>,
    pub anilist: Option<u32>,
}

pub struct NowReading<'a> {
    pub context: &'a ReadingContext,
    pub title: &'a str,
    pub section: Option<&'a str>,
    pub percent: i32,
    pub started_at: i64,
    pub narrator: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Nothing,
    Playback(Instant),
    Reading,
}

pub struct NowPlaying<'a> {
    pub media: &'a PresenceMedia,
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
    #[cfg(test)]
    pub test_endpoints: RefCell<Vec<Endpoint>>,
    #[cfg(test)]
    pub test_poster: RefCell<Option<tokio::sync::oneshot::Receiver<String>>>,
    presence: RefCell<Option<Presence>>,
    enabled: Cell<bool>,
    shown: RefCell<Option<Activity>>,
    source: Cell<Source>,
    reading: Cell<bool>,
    cover_art: Cell<bool>,
    private: RefCell<Option<PrivateMedia>>,
    active: RefCell<PresenceMedia>,
}

impl DiscordPresence {
    pub fn new(runtime: Handle) -> Self {
        Self {
            runtime,
            #[cfg(test)]
            test_endpoints: RefCell::default(),
            #[cfg(test)]
            test_poster: RefCell::default(),
            presence: RefCell::new(None),
            enabled: Cell::new(false),
            shown: RefCell::new(None),
            source: Cell::new(Source::Nothing),
            reading: Cell::new(true),
            cover_art: Cell::new(true),
            private: RefCell::new(Some(PrivateMedia::default())),
            active: RefCell::default(),
        }
    }

    pub fn share_reading(&self, shared: bool) {
        self.reading.set(shared);

        if !shared && self.source.get() == Source::Reading {
            self.publish(None, Source::Nothing);
        }
    }

    fn share_cover_art(&self, shared: bool) {
        if self.cover_art.replace(shared) != shared {
            self.update();
        }
    }

    fn shared_activity(&self) -> Option<Activity> {
        let mut activity = self.shown.borrow().clone()?;

        if !self.cover_art.get() {
            activity.image = None;
            activity.image_text = None;
        }
        Some(activity)
    }

    pub fn hidden(&self, media: &PresenceMedia) -> bool {
        self.private
            .borrow()
            .as_ref()
            .is_none_or(|private| private.contains(media))
    }

    pub fn allows_artwork(&self, media: &PresenceMedia) -> bool {
        self.cover_art.get() && self.enabled.get() && !self.hidden(media)
    }

    fn set_private(&self, private: Option<PrivateMedia>) {
        self.private.replace(private);
        if self.hidden(&self.active.borrow()) {
            self.publish(None, self.source.get());
        }
    }

    fn enable(&self, enabled: bool) {
        if self.enabled.replace(enabled) == enabled {
            return;
        }

        if enabled && self.presence.borrow().is_none() {
            #[cfg(test)]
            let endpoints = self.test_endpoints.borrow().clone();
            #[cfg(not(test))]
            let endpoints = Endpoint::discover();
            let started = Presence::start(&self.runtime, CLIENT_ID, endpoints);

            self.presence.replace(Some(started));
        }
        self.update();
    }

    pub fn show(&self, playing: Option<NowPlaying<'_>>) {
        let source = if playing.is_some() {
            Source::Playback(Instant::now())
        } else {
            Source::Nothing
        };

        self.publish(
            playing.and_then(|playing| {
                if *self.active.borrow() != *playing.media {
                    self.active.borrow_mut().clone_from(playing.media);
                }
                (!self.hidden(playing.media)).then(|| activity(&playing, unix_now()))
            }),
            source,
        );
    }

    pub fn attach_artwork(&self, media: &PresenceMedia, address: &str) {
        if !self.cover_art.get() || self.hidden(media) || *self.active.borrow() != *media {
            return;
        }

        let Some(image) = PublicImage::new(address) else {
            return;
        };
        let Source::Playback(at) = self.source.get() else {
            return;
        };
        let updated = self.shown.borrow().clone().map(|mut activity| {
            activity.image_text = Some(activity.details.clone());
            activity.image = Some(image);
            activity
        });

        if updated.is_some() {
            self.publish(updated, Source::Playback(at));
        }
    }

    pub fn show_reading(&self, reading: Option<NowReading<'_>>) {
        let playback_recent = matches!(
            self.source.get(),
            Source::Playback(at) if at.elapsed() < PLAYBACK_PRECEDENCE
        );

        match reading {
            Some(_) if playback_recent => {}
            Some(reading) if self.reading.get() => {
                let media = &reading.context.media;

                self.active.borrow_mut().clone_from(media);
                self.publish(
                    (!self.hidden(media)).then(|| reading_activity(&reading)),
                    Source::Reading,
                );
            }
            _ if self.source.get() == Source::Reading => self.publish(None, Source::Nothing),
            _ => {}
        }
    }

    fn publish(&self, activity: Option<Activity>, source: Source) {
        self.source.set(source);

        if same(self.shown.borrow().as_ref(), activity.as_ref()) {
            return;
        }

        self.shown.replace(activity);
        self.update();
    }

    fn update(&self) {
        if let Some(presence) = self.presence.borrow().as_ref() {
            presence.set(if self.enabled.get() {
                self.shared_activity()
            } else {
                None
            });
        }
    }

    pub fn clear(&self) {
        self.show(None);
    }

    pub fn shutdown(&self) {
        self.enabled.set(false);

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

fn activity(playing: &NowPlaying<'_>, now: i64) -> Activity {
    let mut activity = Activity::new(playing.kind, playing.title);

    activity.status_display = StatusDisplay::Details;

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

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn reading_activity(reading: &NowReading<'_>) -> Activity {
    let context = reading.context;
    let work = context.work.as_deref().unwrap_or(reading.title);
    let kind = if reading.narrator.is_some() {
        ActivityKind::Listening
    } else {
        ActivityKind::Playing
    };

    let details = match kind {
        ActivityKind::Listening => work.to_owned(),
        _ => format!("Reading {work}"),
    };
    let mut activity = Activity::new(kind, details);

    if kind == ActivityKind::Listening {
        activity.status_display = StatusDisplay::Details;
    }

    let chapter = (context.work.is_some() && reading.title != work).then_some(reading.title);
    let section = reading
        .section
        .filter(|section| !section.is_empty() && Some(*section) != chapter && *section != work);
    let progress = (reading.percent >= PROGRESS_STEP)
        .then(|| format!("{}%", reading.percent / PROGRESS_STEP * PROGRESS_STEP));
    let narration = reading
        .narrator
        .map(|voice| format!("Read aloud by {voice}"));

    let parts: Vec<String> = [
        narration,
        context.part.clone(),
        chapter.map(ToOwned::to_owned),
        section.map(ToOwned::to_owned),
        progress,
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.trim().is_empty())
    .collect();

    activity.state = (!parts.is_empty()).then(|| parts.join(" · "));
    activity.started_at = Some(reading.started_at);
    activity.image = context.artwork.as_deref().and_then(PublicImage::new);
    activity.image_text = Some(format!("{} · {work}", context.kind.label()));
    activity.buttons = context
        .anilist
        .and_then(|id| Button::new("View on AniList", &format!("https://anilist.co/manga/{id}")))
        .into_iter()
        .collect();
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
                && shown.image_text == next.image_text
                && shown.buttons == next.buttons
                && shown.status_display == next.status_display
                && close(shown.started_at, next.started_at)
                && close(shown.ends_at, next.ends_at)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use akaru_app::{PresenceMedia, PrivateMedia};
    use akaru_discord::ActivityKind;
    use serde_json::json;
    use tokio::runtime::Handle;

    use super::{
        DiscordPresence, NowPlaying, NowReading, ReadingContext, ReadingKind, activity,
        reading_activity, same,
    };

    fn playing(media: &PresenceMedia, position: u64, paused: bool) -> NowPlaying<'_> {
        NowPlaying {
            media,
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
        let first = activity(&playing(&PresenceMedia::default(), 100, false), 10_000);
        let tick = activity(&playing(&PresenceMedia::default(), 101, false), 10_001);
        let seek = activity(&playing(&PresenceMedia::default(), 600, false), 10_002);

        assert!(same(Some(&first), Some(&tick)));
        assert!(!same(Some(&first), Some(&seek)));
        assert_eq!(first.started_at, Some(9_900));
        assert_eq!(first.ends_at, Some(11_340));
    }

    #[test]
    fn a_paused_activity_has_no_clock_and_private_artwork_never_leaves() {
        let paused = activity(&playing(&PresenceMedia::default(), 100, true), 10_000);

        assert_eq!(paused.state.as_deref(), Some("Paused · Episode 9"));
        assert_eq!(paused.started_at, None);
        assert_eq!(paused.ends_at, None);
        assert!(paused.payload().get("timestamps").is_none());
        assert_eq!(paused.image, None);
    }

    fn web_novel() -> ReadingContext {
        ReadingContext {
            media: PresenceMedia::reading(108632),
            kind: ReadingKind::WebNovel,
            work: Some("Re:ZERO Web Novel".into()),
            part: Some("Arc 4 · Phase 2".into()),
            artwork: Some(
                "https://s4.anilist.co/file/anilistcdn/media/anime/cover/large/bx108632.jpg".into(),
            ),
            anilist: Some(108632),
        }
    }

    #[tokio::test]
    async fn changing_cover_sharing_updates_playback_and_reading_and_blocks_late_artwork() {
        let presence = DiscordPresence::new(Handle::current());
        let novel = web_novel();
        let poster = novel.artwork.as_deref().unwrap();
        let video = PresenceMedia::reading(1);
        let mut playback = playing(&video, 0, true);
        let payload = || presence.shared_activity().unwrap().payload();

        playback.artwork = Some(poster);
        presence.show(Some(playback));

        assert_eq!(payload()["assets"]["large_image"], poster);

        presence.share_cover_art(false);
        presence.attach_artwork(&video, "https://s4.anilist.co/late.jpg");

        assert!(payload().get("assets").is_none());

        presence.share_cover_art(true);

        assert_eq!(payload()["assets"]["large_image"], poster);

        presence.clear();
        presence.share_cover_art(false);
        presence.show_reading(Some(NowReading {
            context: &novel,
            title: "Chapter 2",
            section: None,
            percent: 10,
            started_at: 5_000,
            narrator: None,
        }));

        assert!(payload().get("assets").is_none());
        assert_eq!(payload()["buttons"][0]["label"], "View on AniList");

        presence.share_cover_art(true);

        assert_eq!(payload()["assets"]["large_image"], poster);
    }

    #[tokio::test]
    async fn private_playback_clears_immediately_and_blocks_artwork_and_reading_fallback() {
        let presence = DiscordPresence::new(Handle::current());
        let video = PresenceMedia::reading(1);
        let mut private = PrivateMedia::default();
        let novel = web_novel();
        let poster = novel.artwork.as_deref().unwrap();

        presence.show(Some(playing(&video, 0, false)));

        assert!(presence.shown.borrow().is_some());

        private.toggle(&video);
        presence.set_private(Some(private.clone()));

        assert!(presence.shown.borrow().is_none());

        presence.show(Some(playing(&video, 1, true)));
        presence.attach_artwork(&video, poster);
        presence.show_reading(Some(NowReading {
            context: &novel,
            title: "Chapter 2",
            section: None,
            percent: 10,
            started_at: 5_000,
            narrator: None,
        }));

        assert!(presence.shown.borrow().is_none());

        private.toggle(&video);
        presence.set_private(Some(private));

        assert!(presence.shown.borrow().is_none());

        presence.show(Some(playing(&video, 2, false)));
        presence.attach_artwork(&novel.media, poster);

        assert!(presence.shown.borrow().as_ref().unwrap().image.is_none());

        presence.attach_artwork(&video, poster);

        assert!(presence.shown.borrow().as_ref().unwrap().image.is_some());
    }

    #[tokio::test]
    async fn manga_shares_page_progress_and_public_links_only_when_allowed() {
        let presence = DiscordPresence::new(Handle::current());
        let manga = ReadingContext {
            media: PresenceMedia::manga(15, None),
            kind: ReadingKind::Manga,
            work: Some("Moonrise".into()),
            artwork: Some("https://s4.anilist.co/cover.jpg".into()),
            anilist: Some(15),
            part: None,
        };

        let update = || {
            presence.show_reading(Some(NowReading {
                context: &manga,
                title: "Chapter 8",
                section: Some("Page 6-7 of 32"),
                percent: 0,
                started_at: 5_000,
                narrator: None,
            }))
        };
        let mut private = PrivateMedia::default();

        update();

        assert_eq!(
            presence.shown.borrow().as_ref().unwrap().payload(),
            json!({
                "type": 0,
                "details": "Reading Moonrise",
                "state": "Chapter 8 · Page 6-7 of 32",
                "timestamps": { "start": 5000 },
                "assets": {
                    "large_image": "https://s4.anilist.co/cover.jpg",
                    "large_text": "Manga · Moonrise",
                },
                "buttons": [{ "label": "View on AniList", "url": "https://anilist.co/manga/15" }],
            })
        );

        presence.share_cover_art(false);

        assert!(
            presence
                .shared_activity()
                .unwrap()
                .payload()
                .get("assets")
                .is_none()
        );

        presence.share_reading(false);
        update();

        assert!(presence.shown.borrow().is_none());

        presence.share_reading(true);
        update();
        private.toggle(&manga.media);
        presence.set_private(Some(private.clone()));

        assert!(presence.shown.borrow().is_none());

        update();

        assert!(presence.shown.borrow().is_none());

        private.toggle(&manga.media);
        presence.set_private(Some(private));
        update();

        assert!(presence.shown.borrow().is_some());

        presence.show_reading(None);

        assert!(presence.shown.borrow().is_none());
    }

    #[test]
    fn a_web_novel_chapter_shows_its_arc_chapter_progress_and_anilist_link() {
        let context = web_novel();
        let reading = reading_activity(&NowReading {
            context: &context,
            title: "Chapter 12",
            section: Some("Chapter 12"),
            percent: 47,
            started_at: 5_000,
            narrator: None,
        });

        assert_eq!(
            reading.payload(),
            json!({
                "type": 0,
                "details": "Reading Re:ZERO Web Novel",
                "state": "Arc 4 · Phase 2 · Chapter 12 · 40%",
                "timestamps": { "start": 5000 },
                "assets": {
                    "large_image": "https://s4.anilist.co/file/anilistcdn/media/anime/cover/large/bx108632.jpg",
                    "large_text": "Web novel · Re:ZERO Web Novel",
                },
                "buttons": [{ "label": "View on AniList", "url": "https://anilist.co/manga/108632" }],
            })
        );
    }

    #[test]
    fn narration_switches_to_listening_and_private_covers_stay_home() {
        let mut context = web_novel();

        context.artwork = Some("asset:covers/arc-4.jpg".into());
        context.anilist = None;

        let reading = reading_activity(&NowReading {
            context: &context,
            title: "Chapter 12",
            section: None,
            percent: 5,
            started_at: 5_000,
            narrator: Some("Heart"),
        });

        assert_eq!(reading.kind, ActivityKind::Listening);
        assert_eq!(reading.details, "Re:ZERO Web Novel");
        assert_eq!(
            reading.state.as_deref(),
            Some("Read aloud by Heart · Arc 4 · Phase 2 · Chapter 12")
        );
        assert_eq!(reading.image, None);
        assert!(reading.buttons.is_empty());
    }

    #[test]
    fn a_standalone_book_names_itself_and_its_section_once() {
        let context = ReadingContext::default();
        let reading = reading_activity(&NowReading {
            context: &context,
            title: "The Midnight Atlas",
            section: Some("The compass"),
            percent: 0,
            started_at: 5_000,
            narrator: None,
        });

        assert_eq!(reading.details, "Reading The Midnight Atlas");
        assert_eq!(reading.state.as_deref(), Some("The compass"));
        assert_eq!(
            reading.image_text.as_deref(),
            Some("Book · The Midnight Atlas")
        );
    }
}
