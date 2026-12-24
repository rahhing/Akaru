use std::{
    sync::{Arc, mpsc::SyncSender},
    time::Duration,
};

use akaru_app::{
    ActivityCategory, App, MediaError, MusicItem, MusicQueue, PlayOptions, RepeatMode, TitleKey,
};
use akaru_player::{
    LoadMode, MediaSource, PlaybackPhase, PlayerCommand, PlayerEvent, PlayerSession, SeekMode,
    SeekTarget, SessionConfig, StartupProfile, mpv::EndFileReason, profile::AudioOutput,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
    task::{AbortHandle, JoinHandle},
    time::{self, Instant},
};

use crate::playback::{self, PlayError, Prepared, Timeline};

#[cfg(not(test))]
const MUSIC_AUDIO_OUTPUT: AudioOutput = AudioOutput::Auto;
#[cfg(test)]
const MUSIC_AUDIO_OUTPUT: AudioOutput = AudioOutput::Null;

const PLAYING_LOOK: Duration = Duration::from_millis(100);
const UNSEEN_LOOK: Duration = Duration::from_millis(300);
const RESTING_LOOK: Duration = Duration::from_secs(1);
const SETTLES_WITHIN: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug)]
pub enum Action {
    Start(Vec<MusicItem>, Option<usize>, bool),
    Insert(Vec<MusicItem>, bool),
    Mix(TitleKey),
    ShuffleArtist(TitleKey),
    Select(usize),
    Previous,
    Next,
    PlayPause,
    Play,
    Pause,
    Stop,
    Seek(Duration),
    SeekRelative(i64),
    Volume(f64),
    Shuffle,
    Repeat,
}

pub enum Command {
    Action(Action),
    Video(bool, Option<SyncSender<()>>),
    Shutdown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub track: Option<Arc<MusicItem>>,
    pub token: u64,
    pub tracks: Arc<Vec<MusicItem>>,
    pub current: Option<usize>,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
    pub stopped: bool,
    pub seekable: bool,
    pub video: bool,
    pub next: bool,
    pub shuffled: bool,
    pub repeat: RepeatMode,
    pub volume: f64,
    pub error: Option<(u64, String)>,
}

struct Track {
    item: Arc<MusicItem>,
    playback: Prepared,
}

struct Entry {
    id: i64,
    index: usize,
    track: Arc<Track>,
    part: usize,
}

impl Entry {
    fn last_part(&self) -> bool {
        self.part + 1 == self.track.playback.parts.len()
    }
}

struct Pending {
    id: u64,
    task: AbortHandle,
}

enum Response {
    Track(u64, Result<Track, PlayError>),
    Mix(u64, bool, Result<Vec<MusicItem>, MediaError>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Request {
    Play(usize),
    Preload(usize),
}

struct Transport {
    app: Arc<App>,
    runtime: Handle,
    view: View,
    queue: MusicQueue,
    session: Option<PlayerSession>,
    player_events: mpsc::UnboundedSender<(u64, PlayerEvent)>,
    session_number: u64,
    current: Option<Entry>,
    staged: Option<Entry>,
    retired: Option<Entry>,
    timeline: Option<Timeline>,
    reporter: Option<JoinHandle<()>>,
    replies: mpsc::UnboundedSender<Response>,
    resolving: Option<(Pending, Request)>,
    mixing: Option<Pending>,
    serial: u64,
    ended: bool,
    failed: bool,
    seeked: bool,
}

impl Transport {
    fn new(
        app: Arc<App>,
        runtime: Handle,
        player_events: mpsc::UnboundedSender<(u64, PlayerEvent)>,
        replies: mpsc::UnboundedSender<Response>,
    ) -> Self {
        Self {
            app,
            runtime,
            player_events,
            replies,
            view: View {
                paused: true,
                volume: 100.0,
                ..View::default()
            },
            queue: MusicQueue::default(),
            session: None,
            session_number: 0,
            current: None,
            staged: None,
            retired: None,
            timeline: None,
            reporter: None,
            resolving: None,
            mixing: None,
            serial: 0,
            ended: false,
            failed: false,
            seeked: false,
        }
    }

    async fn action(&mut self, action: Action) {
        if self.view.video && !matches!(action, Action::Stop | Action::Volume(_) | Action::Pause) {
            return;
        }

        match action {
            Action::Start(tracks, index, shuffle) => self.start(tracks, index, shuffle).await,
            Action::Insert(tracks, next) => {
                if next {
                    self.queue.play_next(tracks);
                } else {
                    self.queue.add_to_queue(tracks);
                }

                self.update_queue();
                if self.current.is_none()
                    && self.resolving.is_none()
                    && self.staged.is_none()
                    && let Some(index) = self.queue.current_index()
                {
                    self.select(index).await;
                } else {
                    self.update_upcoming().await;
                }
            }
            Action::Mix(key) => self.mix(key, false),
            Action::ShuffleArtist(key) => self.mix(key, true),
            Action::Select(index) => self.select(index).await,
            Action::Next => {
                if let Some(index) = self.queue.next_index(true) {
                    self.select(index).await;
                }
            }
            Action::Previous => {
                if (self.ended || self.view.position < Duration::from_secs(3))
                    && let Some(index) = self.queue.previous_index()
                {
                    self.select(index).await;
                } else {
                    if self.ended {
                        self.play().await;
                    } else {
                        self.seek(Duration::ZERO).await;
                    }
                }
            }
            Action::PlayPause if self.view.paused => self.play().await,
            Action::Play => self.play().await,
            Action::Pause | Action::PlayPause => {
                self.send(PlayerCommand::Pause).await;
            }
            Action::Stop => {
                self.stop().await;
                self.queue.start(Vec::new(), None, false);
                self.update_queue();
            }
            Action::Seek(position) => self.seek(position).await,
            Action::SeekRelative(micros) => {
                let delta = Duration::from_micros(micros.unsigned_abs());
                let position = if micros >= 0 {
                    self.view.position.saturating_add(delta)
                } else {
                    self.view.position.saturating_sub(delta)
                };

                self.seek(position).await;
            }
            Action::Volume(volume) => {
                self.view.volume = volume.clamp(0.0, 100.0);
                self.send(PlayerCommand::SetVolume(self.view.volume)).await;
            }
            Action::Shuffle => {
                self.queue.set_shuffle(!self.queue.shuffled());
                self.update_queue();
                self.update_upcoming().await;
            }
            Action::Repeat => {
                let repeat = match self.queue.repeat() {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };

                self.queue.set_repeat(repeat);
                self.update_queue();
                self.update_upcoming().await;
            }
        }
    }

    async fn video(&mut self, active: bool) {
        self.view.video = active;

        if !active {
            return;
        }

        self.cancel_mix();
        if self.current.is_none() {
            self.cancel_resolution();
        }

        if self.send(PlayerCommand::Pause).await {
            self.view.paused = true;
            self.observe();
            return;
        }

        self.stop().await;
    }

    fn update_queue(&mut self) {
        if !self.queue.items().eq(self.view.tracks.iter()) {
            self.view.tracks = Arc::new(self.queue.items().cloned().collect());
        }

        self.view.current = self.queue.current_index();
        self.view.next = self.queue.next_index(true).is_some();
        self.view.shuffled = self.queue.shuffled();
        self.view.repeat = self.queue.repeat();
    }

    async fn start(&mut self, tracks: Vec<MusicItem>, index: Option<usize>, shuffle: bool) {
        if tracks.is_empty() {
            self.notice("There is nothing to play here.");
            return;
        }

        self.queue.start(tracks, index, shuffle);
        self.update_queue();

        if let Some(index) = self.queue.current_index() {
            self.select(index).await;
        }
    }

    async fn select(&mut self, index: usize) {
        if self.queue.item(index).is_none() {
            return;
        }

        self.cancel_mix();
        self.observe();
        self.finish_timeline(false);
        self.current = None;
        self.staged = None;
        self.retired = None;
        self.ended = false;
        self.failed = false;
        self.view.paused = true;
        self.view.stopped = false;
        self.view.seekable = false;
        self.view.position = Duration::ZERO;

        self.send(PlayerCommand::Stop).await;
        self.queue.select(index);
        self.update_queue();
        self.request(Request::Play(index));
    }

    async fn play(&mut self) {
        if self.current.is_none() && (self.resolving.is_some() || self.staged.is_some()) {
            return;
        }

        if self.ended || self.current.is_none() {
            if let Some(index) = self.queue.current_index() {
                self.select(index).await;
            }
        } else {
            self.send(PlayerCommand::Play).await;
        }
    }

    async fn seek(&mut self, position: Duration) {
        let Some(current) = &self.current else {
            return;
        };

        if self.ended {
            return;
        }

        let position = self
            .view
            .duration
            .map_or(position, |duration| position.min(duration));
        let part = current
            .track
            .playback
            .parts
            .iter()
            .rposition(|part| part.offset <= position)
            .unwrap_or_default();

        let target = position.saturating_sub(current.track.playback.parts[part].offset);

        if part == current.part {
            self.send(PlayerCommand::Seek {
                target: SeekTarget::Absolute(target),
                mode: SeekMode::Exact,
            })
            .await;
            return;
        }

        let track = current.track.clone();
        let index = self.queue.current_index().unwrap_or_default();
        let paused = self.view.paused;

        self.cancel_resolution();
        self.staged = None;
        self.retired = None;
        self.failed = false;
        self.seeked = true;

        self.load(track, index, part, Some(target), false, paused)
            .await;
    }

    fn notice(&mut self, message: impl Into<String>) {
        self.serial += 1;
        self.view.error = Some((self.serial, message.into()));
    }

    fn cancel_mix(&mut self) {
        if let Some(pending) = self.mixing.take() {
            pending.task.abort();
        }
    }

    fn mix(&mut self, key: TitleKey, shuffle_artist: bool) {
        self.cancel_mix();

        self.serial += 1;

        let id = self.serial;
        let app = self.app.clone();
        let replies = self.replies.clone();

        let task = self
            .runtime
            .spawn(async move {
                let tracks = if shuffle_artist {
                    app.music_artist_tracks(key).await
                } else {
                    app.music_instant_mix(key).await
                };

                let _ = replies.send(Response::Mix(id, shuffle_artist, tracks));
            })
            .abort_handle();

        self.mixing = Some(Pending { id, task });
    }

    fn cancel_resolution(&mut self) {
        if let Some((pending, _)) = self.resolving.take() {
            pending.task.abort();
        }
    }

    fn request(&mut self, request: Request) {
        if self
            .resolving
            .as_ref()
            .is_some_and(|(_, current)| *current == request)
        {
            return;
        }

        self.cancel_resolution();

        let index = match request {
            Request::Play(index) | Request::Preload(index) => index,
        };

        let Some(item) = self.queue.item(index).cloned() else {
            return;
        };

        if matches!(request, Request::Play(_)) {
            let item = Arc::new(item.clone());

            self.view.track = Some(item);
            self.view.duration = self
                .queue
                .item(index)
                .and_then(|item| item.duration)
                .map(Duration::from);
            self.view.token += 1;
        }

        self.serial += 1;

        let id = self.serial;
        let app = self.app.clone();
        let replies = self.replies.clone();

        let task = self
            .runtime
            .spawn(async move {
                let track = prepare_track(&app, item).await;

                let _ = replies.send(Response::Track(id, track));
            })
            .abort_handle();

        self.resolving = Some((Pending { id, task }, request));
    }

    async fn response(&mut self, response: Response) {
        match response {
            Response::Mix(id, shuffle, result)
                if self.mixing.as_ref().is_some_and(|mix| mix.id == id) =>
            {
                self.mixing = None;

                match result {
                    Ok(tracks) => self.start(tracks, None, shuffle).await,
                    Err(error) => self.notice(crate::text::explain(&error)),
                }
            }
            Response::Track(id, result)
                if self
                    .resolving
                    .as_ref()
                    .is_some_and(|(pending, _)| pending.id == id) =>
            {
                let (_, request) = self
                    .resolving
                    .take()
                    .expect("the response matches the request");

                let track = match result {
                    Ok(track) => Arc::new(track),
                    Err(error) => {
                        self.failed = true;
                        self.view.stopped = self.current.is_none() || self.ended;
                        self.notice(crate::text::explain(&error));
                        return;
                    }
                };
                let part = track.playback.initial_part;

                match request {
                    Request::Play(index) => {
                        self.load(track, index, part, None, false, self.view.video)
                            .await
                    }
                    Request::Preload(index) => {
                        self.load(track, index, part, None, !self.ended, self.view.video)
                            .await
                    }
                };
            }
            _ => {}
        }
    }

    async fn update_upcoming(&mut self) {
        if self.current.is_none() || matches!(self.resolving, Some((_, Request::Play(_)))) {
            return;
        }

        self.cancel_resolution();
        self.failed = false;

        if self.staged.is_some() {
            self.retired = self.staged.take();
            self.send(PlayerCommand::ClearPlaylist).await;
        }

        self.preload().await;
    }

    async fn preload(&mut self) {
        if self.staged.is_some() || self.resolving.is_some() || self.failed {
            return;
        }

        let Some(current) = &self.current else {
            return;
        };

        if !current.last_part() {
            let track = current.track.clone();
            let index = self.queue.current_index().unwrap_or_default();
            let part = current.part + 1;

            self.load(track, index, part, None, !self.ended, self.view.video)
                .await;
        } else if let Some(index) = self.queue.next_index(false) {
            self.request(Request::Preload(index));
        } else if self.ended {
            self.view.paused = true;
            self.view.stopped = true;
        }
    }

    fn session(&mut self) -> Option<&PlayerSession> {
        if self.session.is_none() {
            self.session_number += 1;

            let events = self.player_events.clone();
            let number = self.session_number;
            let mut profile = StartupProfile::audio_only()
                .with_option("keep-open", "no")
                .with_option("user-agent", format!("Akaru/{}", env!("CARGO_PKG_VERSION")));

            profile.audio_output = MUSIC_AUDIO_OUTPUT;

            let listener = Arc::new(move |event: &PlayerEvent| {
                if !event.is_log() {
                    let _ = events.send((number, event.clone()));
                }
            });

            match PlayerSession::start(SessionConfig::new(profile).with_listener(listener)) {
                Ok(session) => self.session = Some(session),
                Err(error) => self.notice(crate::text::explain(&error)),
            }
        }

        self.session.as_ref()
    }

    async fn load(
        &mut self,
        track: Arc<Track>,
        index: usize,
        part: usize,
        start: Option<Duration>,
        append: bool,
        paused: bool,
    ) {
        let mut source: MediaSource = track.playback.parts[part].source.clone();
        let volume = self.view.volume;

        source.start = start.or(source.start);

        let Some(session) = self.session() else {
            self.failed = true;
            self.view.stopped = true;
            return;
        };

        if !append {
            let command = if paused {
                PlayerCommand::Pause
            } else {
                PlayerCommand::Play
            };

            let _ = session.send(PlayerCommand::SetVolume(volume)).await;
            let _ = session.send(command).await;
        }

        let mode = if append {
            LoadMode::AppendPlay
        } else {
            LoadMode::Replace
        };
        let result = session
            .send(PlayerCommand::Load {
                media: source,
                mode,
            })
            .await;
        let id = session
            .property("playlist")
            .ok()
            .and_then(|list| list.as_array().last()?.get("id")?.as_i64());

        match (result, id) {
            (Ok(()), Some(id)) => {
                self.staged = Some(Entry {
                    id,
                    index,
                    track,
                    part,
                });
            }
            (result, _) => {
                self.failed = true;
                self.view.stopped = self.current.is_none() || self.ended;
                self.notice(result.err().map_or_else(
                    || "mpv didn’t return a playlist entry".into(),
                    |error| crate::text::explain(&error),
                ));
            }
        }
    }

    async fn send(&mut self, command: PlayerCommand) -> bool {
        let Some(session) = &self.session else {
            return true;
        };

        match session.send(command).await {
            Ok(()) => true,
            Err(error) => {
                self.notice(crate::text::explain(&error));
                false
            }
        }
    }

    async fn event(&mut self, event: PlayerEvent) {
        match event {
            PlayerEvent::FileStarted { playlist_entry_id } => {
                if self
                    .staged
                    .as_ref()
                    .is_some_and(|entry| entry.id == playlist_entry_id)
                {
                    self.begin_staged();
                    self.preload().await;
                } else if self
                    .retired
                    .as_ref()
                    .is_some_and(|entry| entry.id == playlist_entry_id)
                {
                    self.retired = None;
                    self.send(PlayerCommand::Stop).await;
                    self.staged = None;
                    self.ended = true;
                    self.preload().await;
                }
            }
            PlayerEvent::EndOfFile {
                reason,
                playlist_entry_id,
                ..
            } if self
                .current
                .as_ref()
                .is_some_and(|entry| entry.id == playlist_entry_id) =>
            {
                if reason == EndFileReason::Stop
                    && self
                        .staged
                        .as_ref()
                        .zip(self.current.as_ref())
                        .is_some_and(|(next, current)| Arc::ptr_eq(&next.track, &current.track))
                {
                    return;
                }

                self.ended = true;
                self.view.seekable = false;

                let last = self.current.as_ref().is_some_and(Entry::last_part);

                if reason == EndFileReason::Eof && last {
                    self.view.position = self.view.duration.unwrap_or(self.view.position);
                }
                if reason != EndFileReason::Eof || last {
                    self.finish_timeline(reason == EndFileReason::Eof);
                }
                if reason == EndFileReason::Error {
                    self.notice("Couldn’t play this track. Try again.");
                }
                if self.failed && self.staged.is_none() {
                    self.view.stopped = true;
                    self.view.paused = true;
                }
                if matches!(reason, EndFileReason::Eof | EndFileReason::Error) {
                    self.preload().await;
                }
            }
            PlayerEvent::Seeked => self.seeked = true,
            PlayerEvent::Condemned { .. } | PlayerEvent::Shutdown => {
                self.stop().await;
                self.notice("The music stopped. Press play to start again.");
            }
            _ => {}
        }
    }

    fn begin_staged(&mut self) {
        let Some(entry) = self.staged.take() else {
            return;
        };
        let new_track = self
            .current
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(&current.track, &entry.track));

        if new_track {
            self.finish_timeline(false);

            if self.current.is_some() {
                self.view.token += 1;
            }
            if let Some((timeline, reporter)) = Timeline::start(
                &self.runtime,
                &entry.track.playback,
                self.reporter.take(),
                self.app
                    .tracking()
                    .ok()
                    .map(|profile| (profile, Some(ActivityCategory::Music))),
                None,
            ) {
                self.reporter = Some(reporter);
                self.timeline = Some(timeline);
            }

            self.view.track = Some(entry.track.item.clone());
            self.queue.select(entry.index);
            self.update_queue();
            self.view.duration = entry.track.item.duration.map(Duration::from);
        }

        self.view.position = entry.track.playback.parts[entry.part].offset;
        self.view.stopped = false;
        self.view.seekable = false;
        self.ended = false;
        self.failed = false;
        self.current = Some(entry);
    }

    fn observe(&mut self) {
        let (Some(session), Some(entry)) = (&self.session, &self.current) else {
            return;
        };
        let snapshot = session.snapshot();
        let part = &entry.track.playback.parts[entry.part];

        if snapshot.playlist_entry_id != Some(entry.id)
            || snapshot.path.as_deref() != Some(&part.source.uri)
            || snapshot.phase != PlaybackPhase::Ready
        {
            return;
        }

        if let Some(timeline) = self.timeline.as_mut() {
            timeline.observe(
                entry.track.playback.remote.as_ref(),
                part,
                &snapshot,
                self.seeked,
            );
        }

        self.seeked = false;
        self.view.position = part.offset.saturating_add(snapshot.position);
        self.view.duration = entry
            .track
            .playback
            .remote
            .as_ref()
            .and_then(|remote| remote.session().duration())
            .map(Duration::from)
            .or_else(|| snapshot.duration.map(|duration| part.offset + duration))
            .or(self.view.duration);
        self.view.paused = snapshot.paused;
        self.view.seekable = snapshot.seekable;
    }

    fn next_look(&self, since_stirred: Duration) -> Option<Duration> {
        look_after(
            self.session.is_some() && !(self.view.stopped && self.timeline.is_none()),
            self.view.paused,
            self.app.device().condition().shown,
            since_stirred,
        )
    }

    fn finish_timeline(&mut self, eof: bool) {
        if let Some(mut timeline) = self.timeline.take() {
            timeline.finish(eof);
        }
    }

    async fn stop(&mut self) {
        self.cancel_mix();
        self.cancel_resolution();
        self.observe();
        self.finish_timeline(false);

        self.send(PlayerCommand::Stop).await;
        self.session = None;
        self.session_number += 1;
        self.current = None;
        self.staged = None;
        self.retired = None;
        self.ended = false;
        self.failed = false;
        self.view.track = None;
        self.view.position = Duration::ZERO;
        self.view.duration = None;
        self.view.paused = true;
        self.view.seekable = false;
        self.view.stopped = false;
    }
}

fn look_after(open: bool, paused: bool, shown: bool, since_stirred: Duration) -> Option<Duration> {
    let settling = since_stirred < SETTLES_WITHIN;

    open.then_some(if settling || (!paused && shown) {
        PLAYING_LOOK
    } else if paused {
        RESTING_LOOK
    } else {
        UNSEEN_LOOK
    })
}

async fn wait_for_look(looked: Instant, step: Option<Duration>) {
    match step {
        Some(step) => time::sleep_until(looked + step).await,
        None => std::future::pending().await,
    }
}

async fn prepare_track(app: &App, track: MusicItem) -> Result<Track, PlayError> {
    let options = PlayOptions {
        start: Some(Default::default()),
        ..PlayOptions::default()
    };
    let playback = app
        .prepare_playback(track.key.clone(), options)
        .await
        .map_err(akaru_app::PlayLinkError::from)?;
    let playback = playback::remote(app, playback, None, None).await?;

    Ok(Track {
        item: Arc::new(track),
        playback,
    })
}

pub fn start(
    app: Arc<App>,
    runtime: &Handle,
) -> (
    mpsc::UnboundedSender<Command>,
    watch::Receiver<View>,
    JoinHandle<()>,
) {
    let (send, mut commands) = mpsc::unbounded_channel();
    let (player_events, mut events) = mpsc::unbounded_channel();
    let (replies, mut results) = mpsc::unbounded_channel();
    let (views, receive) = watch::channel(View::default());

    let mut transport = Transport::new(app, runtime.clone(), player_events, replies);

    let task = runtime.spawn(async move {
        let mut looked = Instant::now();

        let mut stirred = looked;

        loop {
            views.send_if_modified(|view| {
                if *view == transport.view {
                    return false;
                }

                *view = transport.view.clone();
                true
            });

            let step = transport.next_look(stirred.elapsed());

            tokio::select! {
                command = commands.recv() => {
                    match command {
                        Some(Command::Action(action)) => transport.action(action).await,
                        Some(Command::Video(active, ack)) => {
                            transport.video(active).await;

                            if let Some(ack) = ack {
                                let _ = ack.send(());
                            }
                        }
                        Some(Command::Shutdown) | None => break,
                    }

                    stirred = Instant::now();
                }
                Some((number, event)) = events.recv() => {
                    if transport.session_number == number {
                        transport.event(event).await;
                        stirred = Instant::now();
                    }
                }
                Some(response) = results.recv() => {
                    transport.response(response).await;
                    stirred = Instant::now();
                }
                () = wait_for_look(looked, step) => {
                    transport.observe();
                    looked = Instant::now();
                }
            }
        }

        transport.stop().await;

        if let Some(reporter) = transport.reporter {
            let _ = reporter.await;
        }
    });

    (send, receive, task)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{PLAYING_LOOK, RESTING_LOOK, SETTLES_WITHIN, UNSEEN_LOOK, look_after};

    #[test]
    fn the_player_is_only_watched_while_something_can_change() {
        let just_now = Duration::ZERO;

        assert_eq!(look_after(false, true, true, just_now), None);
        assert_eq!(look_after(false, false, true, just_now), None);

        assert_eq!(
            look_after(true, false, true, SETTLES_WITHIN),
            Some(PLAYING_LOOK)
        );
        assert_eq!(look_after(true, true, true, just_now), Some(PLAYING_LOOK));
        assert_eq!(
            look_after(true, true, true, SETTLES_WITHIN),
            Some(RESTING_LOOK)
        );

        assert_eq!(
            look_after(true, false, false, SETTLES_WITHIN),
            Some(UNSEEN_LOOK)
        );
        assert_eq!(
            look_after(true, true, false, SETTLES_WITHIN),
            Some(RESTING_LOOK)
        );
    }
}
