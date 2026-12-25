use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io::{BufRead, BufReader},
    process::{Child, Command as Process, Stdio},
    rc::Rc,
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use akaru_app::{App, MemorySecretStore, QueueItem, ServerId, ServerItemId, StartConfig, TitleKey};
use akaru_player::{StoryboardStore, storyboard};
use futures_util::StreamExt;
use slint::{
    ComponentHandle, PhysicalSize, Rgb8Pixel,
    platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    private_unstable_api::re_exports::SlintContext,
};
use zbus::{
    Address, Connection, OwnedObjectPath, OwnedVariant, Proxy,
    connection::Builder,
    fdo::DBusProxy,
    names::BusName,
    proxy::{Builder as ProxyBuilder, CacheProperties},
};

use crate::{
    AppWindow, VideoData,
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    mpris::{Command, Metadata, Properties, Service, Status, bus_name},
    navigation::PlayRequest,
    pages::{
        Command as Navigation, Context, Controller,
        player::{PlayerController, Surface},
    },
    playback, prepare_profile,
    screenshot::{CapturePlatform, Pump},
    ui_runtime,
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
pub(super) const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const WAIT: Duration = Duration::from_secs(8);
pub(super) const CLIP: &[u8] =
    include_bytes!("../../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4");

pub(super) struct PrivateBus(Child);

impl PrivateBus {
    pub(super) fn start() -> (Self, Address) {
        let process = Process::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1", "--nopidfile"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut bus = Self(process);

        let mut stdout = BufReader::new(bus.0.stdout.take().unwrap());
        let mut address = String::new();

        stdout.read_line(&mut address).unwrap();

        (bus, address.trim().parse().unwrap())
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn software_window() -> (Pump, AppWindow) {
    let (sender, events) = channel();
    let (width, height) = (400, 240);
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));

    let _context = SlintContext::new(Box::new(CapturePlatform {
        window: window.clone(),
        clock: clock.clone(),
        events: sender,
    }));
    let pump = Pump {
        clock,
        events,
        window: window.clone(),
        pixels: RefCell::new(vec![Rgb8Pixel::default(); width * height]),
        width,
    };
    let ui = AppWindow::new().unwrap();

    window.set_size(PhysicalSize::new(width as u32, height as u32));
    ui.show().unwrap();

    (pump, ui)
}

pub(super) fn wait_for(pump: &Pump, what: &str, predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;

    loop {
        pump.step();
        if predicate() {
            return;
        }

        assert!(Instant::now() < deadline, "timed out waiting for {what}");

        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) async fn proxy<'a>(
    connection: &Connection,
    name: &'a str,
    interface: &'a str,
) -> Proxy<'a> {
    ProxyBuilder::new(connection)
        .destination(name)
        .path(PATH)
        .interface(interface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .unwrap()
}

pub(super) async fn has_owner(connection: &Connection, name: &str) -> bool {
    let dbus = DBusProxy::new(connection).await.unwrap();
    let name = BusName::try_from(name).unwrap();

    dbus.name_has_owner(name).await.unwrap()
}

pub(super) async fn read_metadata(player: &Proxy<'_>) -> HashMap<String, OwnedVariant> {
    player.get_property("Metadata").await.unwrap()
}

#[test]
fn private_mpris_bus_exports_metadata_and_dispatches_commands() {
    let (_bus, address) = PrivateBus::start();
    let (pump, _ui) = software_window();
    let runtime = ui_runtime().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let artwork = dir.path().join("cover #1.png");
    let name = bus_name();
    let mut metadata = Metadata::new("The First Broadcast".to_owned());

    std::fs::write(&artwork, b"artwork").unwrap();

    metadata.artist = Some("Northern Signal · S1 E1".to_owned());
    metadata.album = Some("Northern Signal".to_owned());
    metadata.length = Some(Duration::from_secs(120));
    metadata.artwork = Some(artwork.clone());

    let track = metadata.id.clone();
    let mut properties = Properties {
        metadata: Arc::new(metadata),
        status: Status::Playing,
        can_play: true,
        can_seek: true,
        can_next: false,
        can_previous: false,
        volume: 0.8,
        rate: 1.0,
    };
    let received = Rc::new(RefCell::new(Vec::new()));
    let handler = received.clone();

    let service = Service::start_on(
        runtime.handle(),
        Builder::address(address.clone()),
        properties.clone(),
        Duration::from_secs(2),
        move |command| handler.borrow_mut().push(command),
    );
    let client = runtime.block_on(Builder::address(address).build()).unwrap();

    wait_for(&pump, "the D-Bus name", || {
        runtime.block_on(has_owner(&client, &name))
    });

    let (root, player, notifications) = runtime.block_on(async {
        (
            proxy(&client, &name, ROOT).await,
            proxy(&client, &name, PLAYER).await,
            proxy(&client, &name, "org.freedesktop.DBus.Properties").await,
        )
    });

    let (mut changes, mut jumps) = runtime.block_on(async {
        (
            notifications
                .receive_signal("PropertiesChanged")
                .await
                .unwrap(),
            player.receive_signal("Seeked").await.unwrap(),
        )
    });

    runtime.block_on(async {
        let values = read_metadata(&player).await;
        let art_url = <&str>::try_from(&values["mpris:artUrl"]).unwrap();

        assert_eq!(
            root.get_property::<String>("Identity").await.unwrap(),
            "akaru"
        );
        assert_eq!(
            root.get_property::<String>("DesktopEntry").await.unwrap(),
            "akaru"
        );
        assert!(root.get_property::<bool>("CanRaise").await.unwrap());
        assert_eq!(
            player
                .get_property::<String>("PlaybackStatus")
                .await
                .unwrap(),
            "Playing"
        );
        assert_eq!(
            player.get_property::<i64>("Position").await.unwrap(),
            2_000_000
        );
        assert!(player.get_property::<bool>("CanSeek").await.unwrap());
        assert!(!player.get_property::<bool>("CanGoNext").await.unwrap());
        assert!(!player.get_property::<bool>("CanGoPrevious").await.unwrap());
        assert_eq!(
            OwnedObjectPath::try_from(values["mpris:trackid"].clone()).unwrap(),
            track
        );
        assert_eq!(
            <&str>::try_from(&values["xesam:title"]).unwrap(),
            "The First Broadcast"
        );
        assert_eq!(
            Vec::<String>::try_from(values["xesam:artist"].clone()).unwrap(),
            ["Northern Signal · S1 E1"]
        );
        assert_eq!(
            <&str>::try_from(&values["xesam:album"]).unwrap(),
            "Northern Signal"
        );
        assert_eq!(i64::try_from(&values["mpris:length"]).unwrap(), 120_000_000);
        assert!(art_url.starts_with("file://"));
        assert_eq!(
            url::Url::parse(art_url).unwrap().to_file_path().unwrap(),
            artwork
        );

        player.call::<_, _, ()>("Next", &()).await.unwrap();
        player.call::<_, _, ()>("Previous", &()).await.unwrap();
        player
            .call::<_, _, ()>(
                "SetPosition",
                &(OwnedObjectPath::try_from("/other").unwrap(), 5_000_000_i64),
            )
            .await
            .unwrap();
        player
            .call::<_, _, ()>("SetPosition", &(&track, 120_000_001_i64))
            .await
            .unwrap();
    });

    pump.step();

    assert!(received.borrow().is_empty());

    service.update(properties.clone(), Duration::from_secs(3), false);

    runtime.block_on(async {
        assert_eq!(
            player.get_property::<i64>("Position").await.unwrap(),
            3_000_000
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(75), changes.next())
                .await
                .is_err()
        );
    });

    properties.can_next = true;
    properties.can_previous = true;
    properties.status = Status::Paused;

    Arc::make_mut(&mut properties.metadata).artwork =
        Some("https://server.example/item?api_key=private".into());
    service.update(properties, Duration::from_secs(10), true);

    runtime.block_on(async {
        let change = tokio::time::timeout(WAIT, changes.next())
            .await
            .unwrap()
            .unwrap();
        let (_, updated, _): (String, HashMap<String, OwnedVariant>, Vec<String>) =
            change.body().deserialize().unwrap();
        let jumped = tokio::time::timeout(WAIT, jumps.next())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(jumped.body().deserialize::<i64>().unwrap(), 10_000_000);
        assert!(bool::try_from(&updated["CanGoNext"]).unwrap());
        assert!(bool::try_from(&updated["CanGoPrevious"]).unwrap());
        assert!(!updated.contains_key("Position"));
        assert!(!read_metadata(&player).await.contains_key("mpris:artUrl"));

        root.call::<_, _, ()>("Raise", &()).await.unwrap();
        for method in ["Play", "Pause", "PlayPause", "Next", "Previous", "Stop"] {
            player.call::<_, _, ()>(method, &()).await.unwrap();
        }
        player
            .call::<_, _, ()>("Seek", &(-2_000_000_i64,))
            .await
            .unwrap();
        player
            .call::<_, _, ()>("SetPosition", &(&track, 5_000_000_i64))
            .await
            .unwrap();
    });

    wait_for(&pump, "media commands on the Slint loop", || {
        received.borrow().len() == 9
    });

    assert!(matches!(
        received.borrow().as_slice(),
        [
            Command::Raise, Command::Play, Command::Pause, Command::PlayPause, Command::Next,
            Command::Previous, Command::Stop, Command::Seek(-2_000_000), Command::SetPosition(id, 5_000_000),
        ] if id == &track
    ));

    drop(service);
    wait_for(&pump, "the D-Bus name to disappear", || {
        !runtime.block_on(has_owner(&client, &name))
    });
}

#[test]
fn mpris_commands_control_a_loaded_player() {
    let (_bus, address) = PrivateBus::start();
    let (pump, ui) = software_window();
    let runtime = ui_runtime().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let clip = dir.path().join("Orbit of Ash.mp4");
    let name = bus_name();

    std::fs::write(&clip, CLIP).unwrap();

    let (app, prepared, client) = runtime.block_on(async {
        let app = App::start(
            StartConfig {
                database_path: dir.path().join("test.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();

        let prepared = playback::prepare(&app, PlayRequest::Local(clip), None)
            .await
            .unwrap();
        let client = Builder::address(address.clone()).build().await.unwrap();

        (Arc::new(app), prepared, client)
    });
    let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let frames = Frames::open(dir.path().join("frames"));

    let ctx = Context::new(
        &ui,
        app.clone(),
        runtime.handle().clone(),
        Cards::new(artwork, frames),
        StoryboardStore::new(dir.path().join("storyboards"), storyboard::DEFAULT_BUDGET),
        None,
        true,
    );

    ctx.test_mpris_bus.replace(Some(address));

    let player = PlayerController::open(&ctx, &ui, prepared, Surface::Headless).unwrap();
    let weak = Rc::downgrade(&player);
    let stopped = Rc::new(Cell::new(false));
    let stop = stopped.clone();

    ctx.set_navigator(move |navigation| {
        if navigation == Navigation::StopPlayback {
            stop.set(true);
            weak.upgrade().unwrap().leave();
        }
    });
    wait_for(&pump, "the loaded player's D-Bus name", || {
        runtime.block_on(has_owner(&client, &name))
    });

    let proxy = runtime.block_on(proxy(&client, &name, PLAYER));

    wait_for(&pump, "the length of the film", || {
        runtime
            .block_on(read_metadata(&proxy))
            .contains_key("mpris:length")
    });

    let (track, mut jumps) = runtime.block_on(async {
        let metadata = read_metadata(&proxy).await;
        let seeked = proxy.receive_signal("Seeked").await.unwrap();

        assert_eq!(
            <&str>::try_from(&metadata["xesam:title"]).unwrap(),
            "Orbit of Ash"
        );
        assert_eq!(i64::try_from(&metadata["mpris:length"]).unwrap(), 6_000_000);
        assert!(!proxy.get_property::<bool>("CanGoNext").await.unwrap());
        assert!(!proxy.get_property::<bool>("CanGoPrevious").await.unwrap());

        proxy.call::<_, _, ()>("Pause", &()).await.unwrap();

        (
            OwnedObjectPath::try_from(metadata["mpris:trackid"].clone()).unwrap(),
            seeked,
        )
    });
    let video = ui.global::<VideoData>();

    wait_for(&pump, "mpv to pause", || video.get_paused());

    let item = QueueItem {
        key: TitleKey::Server {
            server: ServerId::new("fixture"),
            item: ServerItemId::new("following"),
        },
        title: "Following".to_owned(),
    };

    app.add_to_queue(item).unwrap();
    wait_for(&pump, "the queue to enable Next", || {
        runtime
            .block_on(proxy.get_property::<bool>("CanGoNext"))
            .unwrap()
    });
    app.clear_queue().unwrap();
    wait_for(&pump, "the empty queue to disable Next", || {
        !runtime
            .block_on(proxy.get_property::<bool>("CanGoNext"))
            .unwrap()
    });
    runtime
        .block_on(proxy.call::<_, _, ()>("SetPosition", &(&track, 3_000_000_i64)))
        .unwrap();
    wait_for(&pump, "mpv to seek", || {
        (video.get_progress() - 0.5).abs() < 0.05
    });

    let announced = runtime.block_on(async {
        tokio::time::timeout(WAIT, async {
            while let Some(jump) = jumps.next().await {
                let position = jump.body().deserialize::<i64>().unwrap();

                if (position - 3_000_000).abs() < 250_000 {
                    return true;
                }
            }

            false
        })
        .await
    });

    assert_eq!(announced, Ok(true));

    runtime
        .block_on(proxy.call::<_, _, ()>("PlayPause", &()))
        .unwrap();
    wait_for(&pump, "mpv to resume", || !video.get_paused());
    runtime
        .block_on(proxy.call::<_, _, ()>("Stop", &()))
        .unwrap();
    wait_for(&pump, "the navigation out of playback", || stopped.get());
    wait_for(&pump, "the player to unregister", || {
        !runtime.block_on(has_owner(&client, &name))
    });

    let track = dir.path().join("audio.wav");
    let output = Process::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=8000:cl=mono",
            "-t",
            "8",
            "-metadata",
            "title=Morning Tide",
            "-metadata",
            "artist=Harbor Ensemble",
            "-metadata",
            "album=Field recordings",
        ])
        .arg(&track)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let prepared = runtime
        .block_on(playback::prepare(&app, PlayRequest::Local(track), None))
        .unwrap();
    let player = PlayerController::open(&ctx, &ui, prepared, Surface::Headless).unwrap();

    wait_for(&pump, "tagged audio metadata", || {
        runtime.block_on(async {
            let Ok(metadata) = proxy
                .get_property::<HashMap<String, OwnedVariant>>("Metadata")
                .await
            else {
                return false;
            };

            metadata
                .get("xesam:title")
                .and_then(|title| <&str>::try_from(title).ok())
                == Some("Morning Tide")
        })
    });

    let metadata = runtime.block_on(read_metadata(&proxy));

    assert_eq!(
        Vec::<String>::try_from(metadata["xesam:artist"].clone()).unwrap(),
        ["Harbor Ensemble"]
    );
    assert_eq!(
        <&str>::try_from(&metadata["xesam:album"]).unwrap(),
        "Field recordings"
    );
    assert_eq!(i64::try_from(&metadata["mpris:length"]).unwrap(), 8_000_000);

    player.leave();
    wait_for(&pump, "the audio player to unregister", || {
        !runtime.block_on(has_owner(&client, &name))
    });
}
