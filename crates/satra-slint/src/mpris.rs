use std::{
    borrow::Cow,
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::{
    runtime::Handle,
    sync::{Semaphore, mpsc, watch},
};
use url::Url;
use zbus::{
    ObjectPath, OwnedObjectPath, Variant,
    connection::Builder,
    fdo, interface,
    object_server::{Interface, SignalEmitter},
};

pub const DESKTOP_ENTRY: &str = "satra";

const PATH: &str = "/org/mpris/MediaPlayer2";
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);
static BUS_QUEUE: Semaphore = Semaphore::const_new(1);
static NEXT_TRACK: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
enum ServiceError {
    #[error("the MPRIS connection timed out")]
    ConnectTimeout(#[from] tokio::time::error::Elapsed),
    #[error("could not connect the MPRIS service")]
    Connect(#[source] zbus::Error),
    #[error("could not prepare MPRIS signals")]
    Signals(#[source] zbus::Error),
    #[error("could not emit MPRIS properties")]
    Properties(#[source] zbus::Error),
    #[error("could not emit MPRIS Seeked")]
    Seeked(#[source] zbus::Error),
    #[error("could not close the MPRIS connection")]
    Close(#[source] zbus::Error),
}

#[derive(Clone, Debug)]
pub enum Command {
    Raise,
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    Seek(i64),
    SetPosition(OwnedObjectPath, i64),
    Volume(f64),
    Rate(f64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub id: OwnedObjectPath,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub length: Option<Duration>,
    pub artwork: Option<PathBuf>,
}

impl Metadata {
    pub fn new(title: String) -> Self {
        let sequence = NEXT_TRACK.fetch_add(1, Ordering::Relaxed);
        let id = OwnedObjectPath::try_from(format!("{PATH}/Track/{sequence}"))
            .expect("a numeric track id is a valid object path");

        Self {
            id,
            title,
            artist: None,
            album: None,
            length: None,
            artwork: None,
        }
    }

    fn properties(&self) -> HashMap<&'static str, Variant<'static>> {
        let mut properties = HashMap::from([
            (
                "mpris:trackid",
                Variant::from(ObjectPath::from(self.id.clone())),
            ),
            ("xesam:title", Variant::from(self.title.clone())),
        ]);

        if let Some(artist) = &self.artist {
            properties.insert("xesam:artist", Variant::from(vec![artist.clone()]));
        }
        if let Some(album) = &self.album {
            properties.insert("xesam:album", Variant::from(album.clone()));
        }
        if let Some(length) = self.length {
            properties.insert("mpris:length", Variant::from(micros(length)));
        }
        if let Some(artwork) = self
            .artwork
            .as_ref()
            .and_then(|path| Url::from_file_path(path).ok())
        {
            properties.insert("mpris:artUrl", Variant::from(artwork.to_string()));
        }

        properties
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Properties {
    pub metadata: Arc<Metadata>,
    pub status: Status,
    pub can_play: bool,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub volume: f64,
    pub rate: f64,
}

impl Properties {
    fn changes(&self, previous: &Self) -> HashMap<&'static str, Variant<'static>> {
        let mut changes = HashMap::new();

        if self.metadata != previous.metadata {
            changes.insert("Metadata", Variant::from(self.metadata.properties()));
        }
        if self.status != previous.status {
            changes.insert("PlaybackStatus", Variant::from(self.status.as_str()));
        }
        if self.can_play != previous.can_play {
            changes.insert("CanPlay", Variant::from(self.can_play));
            changes.insert("CanPause", Variant::from(self.can_play));
        }
        if self.can_seek != previous.can_seek {
            changes.insert("CanSeek", Variant::from(self.can_seek));
        }
        if self.can_next != previous.can_next {
            changes.insert("CanGoNext", Variant::from(self.can_next));
        }
        if self.can_previous != previous.can_previous {
            changes.insert("CanGoPrevious", Variant::from(self.can_previous));
        }
        if self.volume != previous.volume {
            changes.insert("Volume", Variant::from(self.volume));
        }
        if self.rate != previous.rate {
            changes.insert("Rate", Variant::from(self.rate));
        }

        changes
    }
}

pub struct Service {
    state: watch::Sender<Properties>,
    position: Arc<AtomicI64>,
    seeks: mpsc::UnboundedSender<i64>,
}

struct Root {
    commands: mpsc::Sender<Command>,
}

struct Player {
    commands: mpsc::Sender<Command>,
    state: watch::Receiver<Properties>,
    position: Arc<AtomicI64>,
}

fn dispatch(commands: &mpsc::Sender<Command>, command: Command) -> fdo::Result<()> {
    commands.try_send(command).map_err(|error| match error {
        mpsc::error::TrySendError::Full(_) => {
            fdo::Error::LimitsExceeded("The player command queue is full".to_owned())
        }
        mpsc::error::TrySendError::Closed(_) => {
            fdo::Error::Disconnected("The player command queue is closed".to_owned())
        }
    })
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) -> fdo::Result<()> {
        dispatch(&self.commands, Command::Raise)
    }

    fn quit(&self) {}

    #[zbus(property(emits_changed_signal = "const"))]
    fn identity(&self) -> &str {
        "Satra"
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn desktop_entry(&self) -> &str {
        DESKTOP_ENTRY
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) -> fdo::Result<()> {
        if self.state.borrow().can_play {
            dispatch(&self.commands, Command::Play)?;
        }

        Ok(())
    }

    fn pause(&self) -> fdo::Result<()> {
        if self.state.borrow().can_play {
            dispatch(&self.commands, Command::Pause)?;
        }

        Ok(())
    }

    fn play_pause(&self) -> fdo::Result<()> {
        if self.state.borrow().can_play {
            dispatch(&self.commands, Command::PlayPause)?;
        }

        Ok(())
    }

    fn stop(&self) -> fdo::Result<()> {
        dispatch(&self.commands, Command::Stop)
    }

    fn next(&self) -> fdo::Result<()> {
        if self.state.borrow().can_next {
            dispatch(&self.commands, Command::Next)?;
        }

        Ok(())
    }

    fn previous(&self) -> fdo::Result<()> {
        if self.state.borrow().can_previous {
            dispatch(&self.commands, Command::Previous)?;
        }

        Ok(())
    }

    fn seek(&self, offset: i64) -> fdo::Result<()> {
        if self.state.borrow().can_seek {
            dispatch(&self.commands, Command::Seek(offset))?;
        }

        Ok(())
    }

    fn set_position(&self, track_id: OwnedObjectPath, position: i64) -> fdo::Result<()> {
        let state = self.state.borrow();

        if state.can_seek
            && state.metadata.id == track_id
            && position >= 0
            && state
                .metadata
                .length
                .is_none_or(|length| position <= micros(length))
        {
            dispatch(&self.commands, Command::SetPosition(track_id, position))?;
        }

        Ok(())
    }

    fn open_uri(&self, _uri: String) {}

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state.borrow().status.as_str().to_owned()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Variant<'static>> {
        self.state.borrow().metadata.properties()
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.position.load(Ordering::Relaxed)
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.borrow().can_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state.borrow().can_previous
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.state.borrow().can_play
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state.borrow().can_play
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.state.borrow().can_seek
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn can_control(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn volume(&self) -> f64 {
        self.state.borrow().volume
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) -> fdo::Result<()> {
        if !volume.is_finite() {
            return Err(fdo::Error::InvalidArgs("Volume must be finite".to_owned()));
        }

        dispatch(&self.commands, Command::Volume(volume.clamp(0.0, 1.0)))
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn rate(&self) -> f64 {
        self.state.borrow().rate
    }

    #[zbus(property)]
    fn set_rate(&self, rate: f64) -> fdo::Result<()> {
        if rate == 0.0 {
            return self.pause();
        }
        if !(self.minimum_rate()..=self.maximum_rate()).contains(&rate) {
            return Err(fdo::Error::InvalidArgs("Rate is out of range".to_owned()));
        }

        dispatch(&self.commands, Command::Rate(rate))
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn minimum_rate(&self) -> f64 {
        0.25
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn maximum_rate(&self) -> f64 {
        4.0
    }
}

pub fn micros(position: Duration) -> i64 {
    i64::try_from(position.as_micros()).unwrap_or(i64::MAX)
}

pub(crate) fn bus_name() -> String {
    format!(
        "org.mpris.MediaPlayer2.satra.instance{}",
        std::process::id()
    )
}

impl Service {
    #[cfg(not(test))]
    pub fn start(
        runtime: &Handle,
        properties: Properties,
        position: Duration,
        apply: impl Fn(Command) + 'static,
    ) -> Self {
        Self::start_on(runtime, Builder::session(), properties, position, apply)
    }

    pub(crate) fn start_on(
        runtime: &Handle,
        builder: Builder<'static>,
        properties: Properties,
        position: Duration,
        apply: impl Fn(Command) + 'static,
    ) -> Self {
        let (state, changes) = watch::channel(properties);
        let (seeks, jumps) = mpsc::unbounded_channel();
        let (commands, mut actions) = mpsc::channel(32);
        let position = Arc::new(AtomicI64::new(micros(position)));
        let published = state.subscribe();

        let player = Player {
            commands,
            state: changes,
            position: position.clone(),
        };

        let _task = slint::spawn_local(async move {
            while let Some(action) = actions.recv().await {
                if published.has_changed().is_err() {
                    break;
                }

                apply(action);
            }
        });

        runtime.spawn(async move {
            let Ok(_slot) = BUS_QUEUE.acquire().await else {
                return;
            };

            if player.state.has_changed().is_ok()
                && let Err(error) = serve(builder, player, jumps).await
            {
                eprintln!("satra-slint: {error}");
            }
        });

        Self {
            state,
            position,
            seeks,
        }
    }

    pub fn update(&self, properties: Properties, position: Duration, seeked: bool) {
        let position = micros(position);

        self.position.store(position, Ordering::Relaxed);
        self.state.send_if_modified(|previous| {
            if *previous == properties {
                return false;
            }

            *previous = properties;
            true
        });

        if seeked {
            let _ = self.seeks.send(position);
        }
    }
}

async fn serve(
    builder: Builder<'static>,
    player: Player,
    mut jumps: mpsc::UnboundedReceiver<i64>,
) -> Result<(), ServiceError> {
    let name = bus_name();
    let mut changes = player.state.clone();

    let mut previous = changes.borrow_and_update().clone();
    let builder = builder
        .serve_at(
            PATH,
            Root {
                commands: player.commands.clone(),
            },
        )
        .serve_at(PATH, player)
        .name(name.as_str());
    let connection = {
        let mut until_closed = changes.clone();

        tokio::select! {
            biased;
            _ = until_closed.wait_for(|_| false) => return Ok(()),
            result = tokio::time::timeout(CONNECTION_TIMEOUT, builder.build()) => {
                result?.map_err(ServiceError::Connect)?
            }
        }
    };
    let emitter = SignalEmitter::new(&connection, PATH).map_err(ServiceError::Signals)?;

    loop {
        tokio::select! {
            biased;
            changed = changes.changed() => {
                if changed.is_err() {
                    break;
                }

                let current = changes.borrow_and_update().clone();
                let changed = current.changes(&previous);

                previous = current;

                if !changed.is_empty() {
                    fdo::Properties::properties_changed(
                        &emitter,
                        Player::name(),
                        changed,
                        Cow::Borrowed(&[]),
                    )
                    .await
                    .map_err(ServiceError::Properties)?;
                }
            }
            position = jumps.recv() => {
                let Some(position) = position else {
                    break;
                };

                Player::seeked(&emitter, position).await.map_err(ServiceError::Seeked)?;
            }
            () = connection.closed() => return Ok(()),
        }
    }

    drop(emitter);
    connection.close().await.map_err(ServiceError::Close)
}
