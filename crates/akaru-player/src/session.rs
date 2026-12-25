use std::{
    collections::{HashMap, VecDeque},
    ffi::{CStr, c_void},
    io, mem,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(any(target_os = "android", test))]
use crate::window::WindowOutput;
use crate::{
    command::{
        ADD_SUBTITLE, CommandPlan, LocalUpdate, MpvOp, PlayerCommand, amplify, compile,
        first_tracks, release_output, reopen_output, subtitle_op, wake_output,
    },
    completion::{Completer, Completion, completion_pair},
    error::{MpvErrorCode, PlayerError},
    events::{LogSeverity, PlayerEvent, PlayerListener},
    loudness::FULL_VOLUME,
    media::{ExternalSubtitle, LoadMode, MediaSource},
    mpv::{
        EndFileReason, MpvEvent, MpvHandle, NOBODY_WAITS, NodeValue, PropertyValue, ProtocolStream,
    },
    output_rest::{OutputRest, RestAction},
    policy::{
        AudioOutputTransition, AudioRecoveryState, AudioReloadReason, ErrorEndFileHold,
        HangVerdict, OperationKind, SignsOfLife, hang_verdict, next_hang_deadline,
    },
    profile::StartupProfile,
    render::{GlRenderContext, GlRenderOptions, SwRenderContext},
    snapshot::{
        ObservedProperty, PlaybackPhase, PlayerSnapshot, SessionId, SnapshotCell, SnapshotChanges,
        fold_property,
    },
    tracks::LoadedTracks,
};

const ADDRESS_REFUSED: [&str; 3] = ["403 Forbidden", "HTTP error 403", "HTTP error 410"];
const CONNECTION_LOST: [&str; 5] = [
    "transfer failed",
    "Stream ends prematurely",
    "Connection to tcp://",
    "Failed to resolve hostname",
    "Will retry at",
];
const SIDE_FILE_REFUSED: &str = "Can not open external file";
const OUTPUT_REFUSED: &str = "the selected video_out (--vo) device";
const ENDS_ELSEWHERE: bool = cfg!(target_os = "ios");
const DO_NOTHING: &str = "ignore";

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct SessionConfig {
    pub profile: StartupProfile,
    pub listener: Option<Arc<dyn PlayerListener>>,
}

impl SessionConfig {
    pub fn new(profile: StartupProfile) -> Self {
        Self {
            profile,
            listener: None,
        }
    }

    pub fn with_listener(mut self, listener: Arc<dyn PlayerListener>) -> Self {
        self.listener = Some(listener);
        self
    }
}

enum RequestCommand {
    Player(PlayerCommand),
    RenderOutput {
        hdr_peak_nits: Option<u32>,
    },
    Property {
        name: &'static str,
        value: PropertyValue,
    },
}

struct Request {
    command: RequestCommand,
    completer: Completer<()>,
}

pub struct PlayerSession {
    id: SessionId,
    core: Arc<MpvHandle>,
    snapshot: Arc<SnapshotCell>,
    inbox: Sender<Request>,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PlayerSession {
    pub fn start(config: SessionConfig) -> Result<Self, PlayerError> {
        let id = SessionId(NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed));
        let core = Arc::new(MpvHandle::create()?);

        core.set_options(&config.profile)?;
        core.initialize()?;
        core.request_log_messages(config.profile.log_level.as_mpv())?;
        for property in ObservedProperty::ALL {
            core.observe(property.userdata(), property.name())?;
        }
        core.stop_before_playing()?;

        let snapshot = Arc::new(SnapshotCell::new(PlayerSnapshot::new(id)));
        let shutdown = Arc::new(AtomicBool::new(false));
        let (inbox, requests) = mpsc::channel();

        let event_loop = EventLoop::new(
            Arc::clone(&core),
            Arc::clone(&snapshot),
            requests,
            Arc::clone(&shutdown),
            config,
            id,
        );
        let thread = thread::Builder::new()
            .name(format!("akaru-mpv-{}", id.0))
            .spawn(move || event_loop.run())
            .map_err(PlayerError::ThreadSpawn)?;

        Ok(Self {
            id,
            core,
            snapshot,
            inbox,
            shutdown,
            thread: Some(thread),
        })
    }

    pub fn open(
        media: MediaSource,
        config: SessionConfig,
    ) -> Result<(Self, Completion<()>), PlayerError> {
        let session = Self::start(config)?;
        let loaded = session.load(media);
        Ok((session, loaded))
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn snapshot(&self) -> Arc<PlayerSnapshot> {
        self.snapshot.load()
    }

    pub fn snapshots(&self) -> Arc<SnapshotCell> {
        Arc::clone(&self.snapshot)
    }

    pub fn send(&self, command: PlayerCommand) -> Completion<()> {
        self.request(RequestCommand::Player(command))
    }

    pub fn set_render_output(&self, hdr_peak_nits: Option<u32>) -> Completion<()> {
        self.request(RequestCommand::RenderOutput { hdr_peak_nits })
    }

    pub fn draw_into_layer(&self, address: i64) -> Completion<()> {
        self.set("wid", PropertyValue::Int(address))
    }

    pub fn draw_on_request(&self) -> Completion<()> {
        self.set("vo", PropertyValue::String("libmpv".into()))
    }

    pub fn show_video(&self, shown: bool) -> Completion<()> {
        let track = if shown { "auto" } else { "no" };

        self.set("vid", PropertyValue::String(track.into()))
    }

    pub fn write_into_the_picture(&self, wanted: bool) -> Completion<()> {
        self.set(
            "avfoundation-pip-composite-osd",
            PropertyValue::Flag(wanted),
        )
    }

    fn set(&self, name: &'static str, value: PropertyValue) -> Completion<()> {
        self.request(RequestCommand::Property { name, value })
    }

    fn request(&self, command: RequestCommand) -> Completion<()> {
        let (completer, completion) = completion_pair();

        if self.inbox.send(Request { command, completer }).is_ok() {
            self.core.wakeup();
        }
        completion
    }

    pub fn load(&self, media: MediaSource) -> Completion<()> {
        self.send(PlayerCommand::Load {
            media,
            mode: LoadMode::Replace,
        })
    }

    pub fn register_stream_protocol(
        &self,
        scheme: &str,
        opener: impl Fn(&str) -> io::Result<ProtocolStream> + Send + Sync + 'static,
    ) -> Result<(), PlayerError> {
        self.core.register_stream_protocol(scheme, opener)
    }

    pub fn render_source(&self) -> RenderSource {
        RenderSource {
            core: Arc::clone(&self.core),
            snapshot: Arc::clone(&self.snapshot),
        }
    }

    #[cfg(any(target_os = "android", test))]
    pub fn window_output(&self) -> WindowOutput {
        WindowOutput::new(Arc::clone(&self.core))
    }

    pub fn property(&self, name: &str) -> Result<NodeValue, MpvErrorCode> {
        self.core.get_property_node(name)
    }
}

#[derive(Clone)]
pub struct RenderSource {
    core: Arc<MpvHandle>,
    snapshot: Arc<SnapshotCell>,
}

impl RenderSource {
    pub fn create_gl(
        &self,
        loader: &dyn Fn(&CStr) -> *const c_void,
        options: GlRenderOptions,
    ) -> Result<GlRenderContext, PlayerError> {
        GlRenderContext::create(Arc::clone(&self.core), loader, options)
    }

    pub fn create_sw(&self) -> Result<SwRenderContext, PlayerError> {
        SwRenderContext::create(Arc::clone(&self.core))
    }

    pub fn show_the_picture_again(&self) -> Result<(), PlayerError> {
        for track in ["no", "auto"] {
            self.core
                .set_property_async(NOBODY_WAITS, "vid", &PropertyValue::String(track.into()))
                .map_err(|code| PlayerError::PropertyWriteFailed {
                    name: "vid".into(),
                    code,
                })?;
        }

        if self.snapshot.load().paused {
            self.core.seek_to_the_same_place()?;
        }

        Ok(())
    }
}

impl Drop for PlayerSession {
    fn drop(&mut self) {
        if self.snapshot.load().phase == PlaybackPhase::Condemned {
            mem::forget(Arc::clone(&self.core));
        }

        let _ = self.core.command_async(NOBODY_WAITS, &["stop".to_owned()]);

        self.shutdown.store(true, Ordering::Release);
        self.core.wakeup();
        if let Some(thread) = self.thread.take()
            && !ENDS_ELSEWHERE
        {
            let _ = thread.join();
        }
    }
}

enum GroupDone {
    Caller(Completer<()>),
    AudioReload(u64),
    SideFile { entry: i64 },
    BeforePlaying { hook: u64 },
    Internal,
}

struct Group {
    remaining: usize,
    failure: Option<PlayerError>,
    done: GroupDone,
    side_files: VecDeque<ExternalSubtitle>,
}

struct SideFiles {
    entry: i64,
    waiting: VecDeque<ExternalSubtitle>,
}

struct PendingOp {
    group: u64,
    kind: OperationKind,
    submitted: Instant,
    label: String,
    tolerate_failure: bool,
    is_property: bool,
}

struct EventLoop {
    core: Arc<MpvHandle>,
    cell: Arc<SnapshotCell>,
    working: PlayerSnapshot,
    changes: SnapshotChanges,
    requests: Receiver<Request>,
    shutdown: Arc<AtomicBool>,
    listener: Option<Arc<dyn PlayerListener>>,
    tracks: Option<LoadedTracks>,
    side_files: Option<SideFiles>,
    pending: HashMap<u64, PendingOp>,
    groups: HashMap<u64, Group>,
    next_userdata: u64,
    next_group: u64,
    hold: ErrorEndFileHold<PlayerEvent>,
    audio: AudioRecoveryState,
    plays_aloud: bool,
    signs: SignsOfLife,
    rest: OutputRest,
    waiting_to_play: Option<Completer<()>>,
    condemned: bool,
}

impl EventLoop {
    fn new(
        core: Arc<MpvHandle>,
        cell: Arc<SnapshotCell>,
        requests: Receiver<Request>,
        shutdown: Arc<AtomicBool>,
        config: SessionConfig,
        id: SessionId,
    ) -> Self {
        Self {
            core,
            cell,
            working: PlayerSnapshot::new(id),
            changes: SnapshotChanges::empty(),
            requests,
            shutdown,
            listener: config.listener,
            tracks: None,
            side_files: None,
            pending: HashMap::new(),
            groups: HashMap::new(),
            next_userdata: 1,
            next_group: 1,
            hold: ErrorEndFileHold::default(),
            audio: AudioRecoveryState::new(Instant::now()),
            plays_aloud: config.profile.plays_aloud(),
            signs: SignsOfLife::new(config.profile.may_wait_for_a_decoder(), Instant::now()),
            rest: OutputRest::new(config.profile.output_rest),
            waiting_to_play: None,
            condemned: false,
        }
    }

    fn run(mut self) {
        loop {
            if self.shutdown.load(Ordering::Acquire) {
                break;
            }
            self.drain_requests();

            let first = self.core.wait_event(self.wait_timeout());
            let mut saw_shutdown = self.handle(first);

            loop {
                let event = self.core.wait_event(Some(Duration::ZERO));

                if event == MpvEvent::None {
                    break;
                }
                saw_shutdown |= self.handle(event);
            }
            for event in self.hold.release() {
                self.deliver(&event);
            }

            self.apply_track_plan();
            self.tick(Instant::now());
            self.publish();
            if saw_shutdown {
                break;
            }
        }
        self.finish();
    }

    fn wait_timeout(&self) -> Option<Duration> {
        let now = Instant::now();
        let hang = next_hang_deadline(self.pending.values().map(|op| (op.kind, &op.submitted)));
        let audio = self.audio.next_deadline();
        let sign = self.next_question();

        hang.into_iter()
            .chain(audio)
            .chain(sign)
            .chain(self.rest.next_deadline())
            .min()
            .map(|deadline| deadline.saturating_duration_since(now))
    }

    fn next_question(&self) -> Option<Instant> {
        let plays =
            self.working.phase == PlaybackPhase::Ready && !self.working.paused && !self.condemned;

        self.signs.ask_at(plays, !self.pending.is_empty())
    }

    fn drain_requests(&mut self) {
        while let Ok(Request { command, completer }) = self.requests.try_recv() {
            if self.condemned {
                completer.complete(Err(PlayerError::SessionCondemned { waited_ms: 0 }));
                continue;
            }

            let plan = match command {
                RequestCommand::Player(PlayerCommand::Play | PlayerCommand::TogglePause)
                    if self.rest.is_released() =>
                {
                    self.waiting_to_play = Some(completer);
                    self.rest.wake(Instant::now());
                    self.submit(wake_output(), GroupDone::Internal);
                    continue;
                }
                RequestCommand::Player(PlayerCommand::Play) if self.rest.is_waking() => {
                    self.answer_waiting_play();
                    self.waiting_to_play = Some(completer);
                    continue;
                }
                RequestCommand::Player(PlayerCommand::Pause | PlayerCommand::TogglePause)
                    if self.rest.is_waking() =>
                {
                    self.rest.stay_paused(Instant::now());
                    self.answer_waiting_play();
                    completer.complete(Ok(()));
                    continue;
                }
                RequestCommand::Player(command) => {
                    if let Some(tracks) = &mut self.tracks {
                        tracks.heed(&command);
                    }
                    compile(&command, &self.working)
                }
                RequestCommand::RenderOutput { hdr_peak_nits } => {
                    Ok(render_output_plan(hdr_peak_nits))
                }
                RequestCommand::Property { name, value } => Ok(CommandPlan {
                    ops: vec![MpvOp::Set {
                        name: name.into(),
                        value,
                    }],
                    local: None,
                }),
            };
            match plan {
                Ok(plan) => self.submit(plan, GroupDone::Caller(completer)),
                Err(error) => completer.complete(Err(error)),
            }
        }
    }

    fn answer_waiting_play(&mut self) {
        if let Some(completer) = self.waiting_to_play.take() {
            completer.complete(Ok(()));
        }
    }

    fn continue_rest(&mut self, now: Instant) {
        match self.rest.next_action(now) {
            Some(RestAction::Release) => self.submit(release_output(), GroupDone::Internal),
            Some(RestAction::Play) => {
                let done = self
                    .waiting_to_play
                    .take()
                    .map_or(GroupDone::Internal, GroupDone::Caller);

                if let Ok(plan) = compile(&PlayerCommand::Play, &self.working) {
                    self.submit(plan, done);
                }
            }
            None => {}
        }
    }

    fn submit(&mut self, plan: CommandPlan, done: GroupDone) {
        let mut waiting = VecDeque::new();

        match plan.local {
            Some(LocalUpdate::Markers(markers)) => {
                self.working.markers = Arc::from(markers);
                self.working.rebuild_segments();
                self.changes
                    .insert(SnapshotChanges::MARKERS | SnapshotChanges::CHAPTERS);
            }
            Some(LocalUpdate::Loading {
                start,
                markers,
                side_files,
                tracks,
            }) => {
                self.tracks = tracks.map(|plan| LoadedTracks::new(*plan, &side_files));
                self.side_files = None;
                waiting = side_files.into();
                self.working.markers = Arc::from(markers);
                self.working.chapters = Arc::from(Vec::new());
                self.working.rebuild_segments();
                self.working.opens_at(start);
                self.set_phase(PlaybackPhase::Loading);
                self.changes.insert(
                    SnapshotChanges::MARKERS
                        | SnapshotChanges::CHAPTERS
                        | SnapshotChanges::POSITION,
                );
            }
            Some(LocalUpdate::Loudness(percent)) => {
                self.working.set_amplified(percent);
                self.changes.insert(SnapshotChanges::VOLUME);
            }
            Some(LocalUpdate::Jump(position)) => self.working.expected_position = position,
            None => {}
        }

        if plan.ops.is_empty() {
            self.finish_group(Group {
                remaining: 0,
                failure: None,
                done,
                side_files: waiting,
            });
            return;
        }

        let group_id = self.next_group;

        self.next_group += 1;

        let mut group = Group {
            remaining: 0,
            failure: None,
            done,
            side_files: waiting,
        };
        let now = Instant::now();

        for op in plan.ops {
            let userdata = self.next_userdata;

            self.next_userdata += 1;

            let label = op.label();
            let (result, tolerate_failure, is_property) = match &op {
                MpvOp::Command {
                    args,
                    tolerate_failure,
                } => (
                    self.core.command_async(userdata, args),
                    *tolerate_failure,
                    false,
                ),
                MpvOp::Set { name, value } => {
                    let result = self.core.set_property_async(userdata, name, value);

                    if result.is_ok() {
                        self.assume_written(name, value);
                    }
                    (result, false, true)
                }
            };
            match result {
                Ok(()) => {
                    let kind = if label == ADD_SUBTITLE {
                        OperationKind::SideFile
                    } else {
                        OperationKind::Write
                    };

                    group.remaining += 1;
                    self.pending.insert(
                        userdata,
                        PendingOp {
                            group: group_id,
                            kind,
                            submitted: now,
                            label,
                            tolerate_failure,
                            is_property,
                        },
                    );
                }
                Err(code) if !tolerate_failure => {
                    group
                        .failure
                        .get_or_insert_with(|| op_failure(is_property, label, code));
                }
                Err(_) => {}
            }
        }

        if group.remaining == 0 {
            self.finish_group(group);
        } else {
            self.groups.insert(group_id, group);
        }
    }

    fn assume_written(&mut self, name: &str, value: &PropertyValue) {
        let Some(property) = ObservedProperty::from_name(name) else {
            return;
        };
        let node = match value {
            PropertyValue::Flag(flag) => NodeValue::Flag(*flag),
            PropertyValue::Int(number) => NodeValue::Int(*number),
            PropertyValue::Double(number) => NodeValue::Double(*number),
            PropertyValue::String(text) => NodeValue::String(text.clone()),
            PropertyValue::StringList(items) => {
                NodeValue::Array(items.iter().cloned().map(NodeValue::String).collect())
            }
        };

        let changes = fold_property(&mut self.working, property, &node);

        self.changes.insert(changes);
    }

    fn finish_group(&mut self, group: Group) {
        match group.done {
            GroupDone::Caller(completer) => completer.complete(group.failure.map_or(Ok(()), Err)),
            GroupDone::AudioReload(generation) => {
                self.audio.complete_reload(generation);
            }
            GroupDone::SideFile { entry } => self.add_side_file(entry),
            GroupDone::BeforePlaying { hook } => self.core.go_on_playing(hook),
            GroupDone::Internal => {}
        }
    }

    fn add_side_file(&mut self, entry: i64) {
        let Some(files) = self
            .side_files
            .as_mut()
            .filter(|files| files.entry == entry)
        else {
            return;
        };

        if let Some(subtitle) = files.waiting.pop_front() {
            let plan = CommandPlan {
                ops: vec![subtitle_op(&subtitle)],
                local: None,
            };

            self.submit(plan, GroupDone::SideFile { entry });
        } else {
            self.side_files = None;
        }
    }

    fn reply(&mut self, userdata: u64, error: i32, result: &NodeValue) {
        let Some(op) = self.pending.remove(&userdata) else {
            return;
        };

        if op.label == "af" && !op.tolerate_failure && MpvErrorCode::check(error).is_err() {
            self.drop_amplifier();
        }

        let Some(group) = self.groups.get_mut(&op.group) else {
            return;
        };

        if let Err(code) = MpvErrorCode::check(error)
            && !op.tolerate_failure
        {
            group
                .failure
                .get_or_insert_with(|| op_failure(op.is_property, op.label, code));
        }
        if !group.side_files.is_empty()
            && let Some(entry) = result.get("playlist_entry_id").and_then(NodeValue::as_i64)
        {
            self.side_files = Some(SideFiles {
                entry,
                waiting: mem::take(&mut group.side_files),
            });
        }

        group.remaining = group.remaining.saturating_sub(1);
        if group.remaining == 0
            && let Some(group) = self.groups.remove(&op.group)
        {
            self.finish_group(group);
        }
    }

    fn handle(&mut self, event: MpvEvent) -> bool {
        if !matches!(event, MpvEvent::None) && self.hold.is_holding() && self.hold.count_dequeued()
        {
            for held in self.hold.release() {
                self.deliver(&held);
            }
        }

        if !matches!(event, MpvEvent::None) {
            self.signs.heard(Instant::now());
        }

        match event {
            MpvEvent::None | MpvEvent::Other => {}
            MpvEvent::Shutdown => {
                self.emit(PlayerEvent::Shutdown);
                self.set_phase(PlaybackPhase::Closed);
                return true;
            }
            MpvEvent::Log {
                prefix,
                level,
                text,
            } => {
                if let Some(status) = http_status(&text) {
                    self.working.http_error = Some(status);
                }
                if CONNECTION_LOST.iter().any(|words| text.contains(words)) {
                    self.working.connection_lost = true;
                }
                if ADDRESS_REFUSED.iter().any(|words| text.contains(words)) {
                    self.working.address_refused = true;
                } else if text.contains(SIDE_FILE_REFUSED) {
                    self.working.address_refused = false;
                    self.working.http_error = None;
                    self.working.connection_lost = false;
                } else if text.contains(OUTPUT_REFUSED) {
                    self.working.output_refused = true;
                    self.changes.insert(SnapshotChanges::VIDEO);
                }
                self.emit(PlayerEvent::Log {
                    severity: LogSeverity::from_mpv(&level),
                    prefix,
                    text,
                });
            }
            MpvEvent::PropertyChange { userdata, value } => self.property_changed(userdata, &value),
            MpvEvent::CommandReply {
                userdata,
                error,
                result,
            } => self.reply(userdata, error, &result),
            MpvEvent::SetPropertyReply { userdata, error }
            | MpvEvent::GetPropertyReply {
                userdata, error, ..
            } => self.reply(userdata, error, &NodeValue::None),
            MpvEvent::StartFile { playlist_entry_id } => {
                if self.rest.is_released() {
                    self.rest.stay_paused(Instant::now());
                    self.rest.pause_changed(self.working.paused, Instant::now());
                    self.submit(reopen_output(), GroupDone::Internal);
                }
                self.working.address_refused = false;
                self.working.output_refused = false;
                self.working.http_error = None;
                self.working.connection_lost = false;
                self.working.playlist_entry_id = Some(playlist_entry_id);
                self.set_phase(PlaybackPhase::Loading);
                self.emit(PlayerEvent::FileStarted { playlist_entry_id });
            }
            MpvEvent::EndFile {
                reason,
                error,
                playlist_entry_id,
            } => {
                self.audio.set_file_loaded(false, Instant::now());
                if self.working.phase != PlaybackPhase::Loading {
                    self.working.expected_position = Duration::ZERO;
                }

                let error = MpvErrorCode::check(error).err();

                match reason {
                    EndFileReason::Error => {
                        self.hold.begin();
                        self.set_phase(PlaybackPhase::Failed);
                    }
                    EndFileReason::Eof => self.set_phase(PlaybackPhase::Ended),
                    EndFileReason::Stop
                    | EndFileReason::Quit
                    | EndFileReason::Redirect
                    | EndFileReason::Unknown(_) => {
                        if self.working.phase != PlaybackPhase::Loading {
                            self.set_phase(PlaybackPhase::Idle);
                        }
                    }
                }
                self.emit(PlayerEvent::EndOfFile {
                    reason,
                    error,
                    playlist_entry_id,
                });
            }
            MpvEvent::FileLoaded => {
                self.audio.set_file_loaded(true, Instant::now());
                self.set_phase(if self.working.end_reached {
                    PlaybackPhase::Ended
                } else {
                    PlaybackPhase::Ready
                });
                if let Some(tracks) = &mut self.tracks {
                    tracks.file_opened();
                }
                self.emit(PlayerEvent::FileLoaded);
                if let Some(entry) = self.working.playlist_entry_id {
                    self.add_side_file(entry);
                }
            }
            MpvEvent::Hook { id } => self.choose_first_tracks(id),
            MpvEvent::Idle => {}
            MpvEvent::VideoReconfig => self.emit(PlayerEvent::VideoReconfigured),
            MpvEvent::AudioReconfig => self.keep_amplified(),
            MpvEvent::Seek => self.emit(PlayerEvent::Seeked),
            MpvEvent::PlaybackRestart => self.emit(PlayerEvent::PlaybackRestarted),
            MpvEvent::QueueOverflow => self.emit(PlayerEvent::EventQueueOverflowed),
        }
        false
    }

    fn keep_amplified(&mut self) {
        if let Some(percent) = self.working.amplified {
            self.submit(
                CommandPlan {
                    ops: vec![amplify(percent)],
                    local: None,
                },
                GroupDone::Internal,
            );
        }
    }

    fn drop_amplifier(&mut self) {
        self.working.amplifier_missing = true;
        self.working.set_amplified(None);
        self.working.volume = FULL_VOLUME;
        self.changes.insert(SnapshotChanges::VOLUME);
    }

    fn property_changed(&mut self, userdata: u64, value: &NodeValue) {
        let Some(property) = ObservedProperty::from_userdata(userdata) else {
            return;
        };
        let changes = fold_property(&mut self.working, property, value);

        self.changes.insert(changes);

        let now = Instant::now();
        match property {
            ObservedProperty::CurrentAo => {
                if let Some(output) = value.as_str() {
                    let is_lost = output == "null" && self.plays_aloud;

                    match self.audio.set_current_output_null(is_lost, now) {
                        AudioOutputTransition::FellBackToNull => {
                            self.emit(PlayerEvent::AudioOutputFellBack)
                        }
                        AudioOutputTransition::Recovered => {
                            self.emit(PlayerEvent::AudioOutputRecovered)
                        }
                        AudioOutputTransition::None => {}
                    }
                }
            }
            ObservedProperty::Pause => self.rest.pause_changed(self.working.paused, now),
            ObservedProperty::AudioDeviceList => {
                self.audio.on_device_list_changed(now);
            }
            _ => {}
        }
    }

    fn choose_first_tracks(&mut self, hook: u64) {
        if let Ok(value) = self
            .core
            .get_property_node(ObservedProperty::TrackList.name())
        {
            let changes = fold_property(&mut self.working, ObservedProperty::TrackList, &value);

            self.changes.insert(changes);
        }

        let plan = self
            .tracks
            .as_mut()
            .and_then(|tracks| tracks.first_selection(&self.working.tracks))
            .map(first_tracks)
            .unwrap_or_default();

        self.submit(plan, GroupDone::BeforePlaying { hook });
    }

    fn apply_track_plan(&mut self) {
        let Some(selection) = self
            .tracks
            .as_mut()
            .and_then(|tracks| tracks.selection(&self.working.tracks))
        else {
            return;
        };

        if let Ok(plan) = compile(
            &PlayerCommand::ApplyTrackSelection(selection),
            &self.working,
        ) {
            self.submit(plan, GroupDone::Internal);
        }
    }

    fn tick(&mut self, now: Instant) {
        if self.condemned {
            return;
        }
        if let HangVerdict::Condemned { waited } = hang_verdict(
            self.pending.values().map(|op| (op.kind, &op.submitted)),
            now,
        ) {
            self.condemn(waited);
            return;
        }
        if self.next_question().is_some_and(|due| now >= due) {
            let question = MpvOp::Command {
                args: vec![DO_NOTHING.into()],
                tolerate_failure: true,
            };

            self.submit(
                CommandPlan {
                    ops: vec![question],
                    local: None,
                },
                GroupDone::Internal,
            );
        }

        self.continue_rest(now);

        if let Some(action) = self.audio.next_reload(now) {
            if action.reason == AudioReloadReason::GiveUp {
                tracing::warn!(
                    session = self.working.session.0,
                    "audio output recovery gave up"
                );
                self.emit(PlayerEvent::AudioOutputFailed);
                return;
            }
            self.emit(PlayerEvent::AudioReloadIssued {
                reason: action.reason,
                attempt: action.attempt,
            });
            if let Ok(plan) = compile(&PlayerCommand::ReloadAudioOutput, &self.working) {
                self.submit(plan, GroupDone::AudioReload(action.request_generation));
            }
        }
    }

    fn condemn(&mut self, waited: Duration) {
        tracing::warn!(
            session = self.working.session.0,
            waited_ms = waited.as_millis(),
            "mpv write hung; condemning the session"
        );
        self.condemned = true;

        let waited_ms = u64::try_from(waited.as_millis()).unwrap_or(u64::MAX);

        self.pending.clear();
        for (_, group) in self.groups.drain() {
            if let GroupDone::Caller(completer) = group.done {
                completer.complete(Err(PlayerError::SessionCondemned { waited_ms }));
            }
        }
        self.set_phase(PlaybackPhase::Condemned);
        self.emit(PlayerEvent::Condemned { waited });
    }

    fn set_phase(&mut self, phase: PlaybackPhase) {
        if self.working.phase != phase {
            self.working.phase = phase;
            self.changes.insert(SnapshotChanges::PHASE);
        }
    }

    fn emit(&mut self, event: PlayerEvent) {
        if self.hold.should_hold(event.is_log()) {
            self.hold.hold(event);
            return;
        }
        self.deliver(&event);
    }

    fn deliver(&self, event: &PlayerEvent) {
        if let Some(listener) = &self.listener {
            listener.on_event(event);
        }
    }

    fn publish(&mut self) {
        if self.changes.is_empty() {
            return;
        }
        self.changes.insert(self.working.settle());
        self.working.revision += 1;
        self.working.changes = mem::take(&mut self.changes);
        self.cell.publish(self.working.clone());
    }

    fn finish(mut self) {
        for (_, group) in self.groups.drain() {
            if let GroupDone::Caller(completer) = group.done {
                completer.complete(Err(PlayerError::SessionClosed));
            }
        }
        while let Ok(Request { completer, .. }) = self.requests.try_recv() {
            completer.complete(Err(PlayerError::SessionClosed));
        }
        self.set_phase(PlaybackPhase::Closed);
        self.publish();
    }
}

fn render_output_plan(hdr_peak_nits: Option<u32>) -> CommandPlan {
    let (primaries, transfer, tone_mapping, peak) = match hdr_peak_nits {
        Some(peak) => ("bt.2020", "pq", "clip", peak.to_string()),
        None => ("bt.709", "srgb", "bt.2390", "auto".into()),
    };

    let ops = [
        ("target-colorspace-hint", "no"),
        ("target-prim", primaries),
        ("target-trc", transfer),
        ("target-peak", &peak),
        ("tone-mapping", tone_mapping),
    ]
    .map(|(name, value)| MpvOp::Set {
        name: name.into(),
        value: PropertyValue::String(value.into()),
    });

    CommandPlan {
        ops: ops.into(),
        local: None,
    }
}

fn http_status(text: &str) -> Option<u16> {
    let (_, rest) = text.split_once("HTTP error ")?;
    let status = rest.split_whitespace().next()?.parse().ok()?;

    (400..600).contains(&status).then_some(status)
}

fn op_failure(is_property: bool, label: String, code: MpvErrorCode) -> PlayerError {
    if is_property {
        PlayerError::PropertyWriteFailed { name: label, code }
    } else {
        PlayerError::CommandFailed {
            command: label,
            code,
        }
    }
}
