#[cfg(target_os = "macos")]
use std::{
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
};
use std::{process::Command, thread, time::Duration};

use slint::{ComponentHandle, PhysicalSize};

use super::{Work, step};
use crate::{
    AppWindow, Motion, Options, PageKind,
    navigation::Page,
    router::Video,
    screenshot::{Pump, setup},
    synthetic_key,
};

const CHILD: &str = "AKARU_IDLE_SESSION_CHILD";
#[cfg(target_os = "linux")]
const ONLY_THIS_COMPUTER: &str = "ip link set lo up && exec \"$@\"";
#[cfg(target_os = "macos")]
const ONLY_THIS_COMPUTER: &str = r#"(version 1)
(allow default)
(deny network-outbound (literal "/private/var/run/mDNSResponder"))
(deny network-outbound (remote tcp "*:*"))
(deny network-outbound (remote udp "*:53"))
(deny network-outbound (remote udp "*:123"))
(deny network-outbound (remote udp "*:443"))
(allow network-outbound (remote tcp "localhost:*"))"#;
#[cfg(target_os = "macos")]
const OUTSIDE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 443);
#[cfg(target_os = "macos")]
const A_SHORT_TRY: Duration = Duration::from_millis(200);
const MODULE: &str = "screenshot::review_shots::idle::session";
const WINDOW: PhysicalSize = PhysicalSize {
    width: 1024,
    height: 640,
};
const SLOWEST_PICTURE: Duration = Duration::from_secs(90);
const LOADING: Duration = Duration::from_millis(500);
const COARSE: Duration = Duration::from_millis(100);
const PAUSE: Duration = Duration::from_millis(1);
const WATCHED_FOR: Duration = Duration::from_secs(36);
const BACKDROP_ROTATIONS: usize = 50;

struct Visit {
    page: Page,
    kind: PageKind,
    redraws: usize,
}

impl Visit {
    fn still(page: Page, kind: PageKind) -> Self {
        Self {
            page,
            kind,
            redraws: 0,
        }
    }

    fn rotating(page: Page, kind: PageKind) -> Self {
        Self {
            page,
            kind,
            redraws: BACKDROP_ROTATIONS,
        }
    }
}

fn media_pages() -> Vec<Visit> {
    vec![
        Visit::still(Page::Discover, PageKind::Discover),
        Visit::rotating(Page::Libraries, PageKind::Libraries),
        Visit::rotating(Page::library("all"), PageKind::Library),
        Visit::still(Page::title(synthetic_key("1")), PageKind::Title),
        Visit::still(Page::Music, PageKind::Music),
        Visit::still(Page::Manga, PageKind::Manga),
        Visit::still(Page::Novels, PageKind::Novels),
        Visit::still(Page::Books, PageKind::Books),
        Visit::rotating(Page::Home, PageKind::Home),
    ]
}

fn tool_pages() -> Vec<Visit> {
    vec![
        Visit::still(
            Page::MatchInbox(akaru_app::MatchInboxTab::ToReview),
            PageKind::MatchInbox,
        ),
        Visit::still(Page::Accounts, PageKind::Accounts),
        Visit::still(Page::MyLists(Default::default()), PageKind::MyLists),
        Visit::still(Page::Stats, PageKind::Stats),
        Visit::still(Page::Downloads(Default::default()), PageKind::Downloads),
        Visit::still(Page::Profiles, PageKind::Profiles),
        Visit::still(Page::Schedule, PageKind::Schedule),
        Visit::still(Page::Extensions(Default::default()), PageKind::Extensions),
        Visit::still(
            Page::Settings(akaru_app::SettingsTab::App),
            PageKind::Settings,
        ),
    ]
}

fn pass_time(pump: &Pump, length: Duration) -> Work {
    let steps = length.as_millis() / COARSE.as_millis();

    (0..steps).fold(Work::default(), |total, _| {
        thread::sleep(PAUSE);

        let work = step(pump, COARSE);

        Work {
            redraws: total.redraws + work.redraws,
            painted: total.painted + work.painted,
        }
    })
}

pub(super) fn load(pump: &Pump, ready: impl Fn() -> bool) {
    let started = std::time::Instant::now();

    while started.elapsed() < LOADING || !ready() {
        assert!(started.elapsed() < SLOWEST_PICTURE, "still loading");

        step(pump, Duration::from_millis(16));
        thread::sleep(Duration::from_millis(8));
    }
}

fn runs_alone(test: &str) -> bool {
    in_its_own_process(&format!("{MODULE}::{test}"))
}

pub(crate) fn in_its_own_process(test: &str) -> bool {
    is_the_child(Command::new(std::env::current_exe().unwrap()), test)
}

#[cfg(target_os = "linux")]
pub(crate) fn in_its_own_process_without_network(test: &str) -> bool {
    let mut command = Command::new("unshare");

    command
        .args(["--user", "--map-root-user", "--net", "--"])
        .args(["sh", "-c", ONLY_THIS_COMPUTER, "sh"])
        .arg(std::env::current_exe().unwrap());

    is_the_child(command, test)
}

#[cfg(target_os = "macos")]
pub(crate) fn in_its_own_process_without_network(test: &str) -> bool {
    let program = std::env::current_exe().unwrap();

    if is_closed_off() {
        return is_the_child(Command::new(program), test);
    }

    let mut command = Command::new("sandbox-exec");

    command.args(["-p", ONLY_THIS_COMPUTER]).arg(program);

    assert!(!is_the_child(command, test), "{test} can reach the network");

    false
}

#[cfg(target_os = "macos")]
fn is_closed_off() -> bool {
    TcpStream::connect_timeout(&OUTSIDE, A_SHORT_TRY)
        .is_err_and(|error| error.kind() == ErrorKind::PermissionDenied)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn in_its_own_process_without_network(test: &str) -> bool {
    println!("{test} is skipped: nothing closes off the network for it here");

    false
}

fn is_the_child(mut command: Command, test: &str) -> bool {
    let alone = std::env::var_os(CHILD).is_some();

    if !alone {
        let folder = tempfile::tempdir().unwrap();
        let output = command
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .env("HOME", folder.path())
            .env("XDG_RUNTIME_DIR", folder.path())
            .env("XDG_CONFIG_HOME", folder.path())
            .env("XDG_DATA_HOME", folder.path())
            .env("XDG_CACHE_HOME", folder.path())
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .output()
            .unwrap();

        println!("{}", String::from_utf8_lossy(&output.stdout));

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    alone
}

pub(super) fn offline_session() -> (Pump, AppWindow, crate::Session) {
    offline_session_of(WINDOW, false)
}

pub(super) fn offline_session_of(
    window: PhysicalSize,
    touch: bool,
) -> (Pump, AppWindow, crate::Session) {
    let mut options = Options::parse(
        [
            "--offline".to_owned(),
            "--size".to_owned(),
            format!("{}x{}", window.width, window.height),
        ]
        .into_iter(),
    )
    .unwrap();

    options.touch = touch;

    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, Video::Still).unwrap();

    ui.global::<Motion>().set_live(true);
    session.router.start(Page::Home);

    (pump, ui, session)
}

pub(super) fn seed_pictures(session: &crate::Session) {
    let picture = slint::Image::from_rgb8(slint::SharedPixelBuffer::new(16, 9));

    for index in 0..=12 {
        for size in ["1440/640", "360/540"] {
            let url = format!("https://picsum.photos/seed/akaru-{index}/{size}");

            session.artwork.seed(&url, &picture);
        }
    }
}

fn stays_idle(visits: Vec<Visit>) {
    let (pump, ui, session) = offline_session();

    let mut restless = Vec::new();

    for visit in visits {
        session.router.open(visit.page);
        load(&pump, || {
            !session.router.loading() && session.artwork.pending() == 0
        });
        pass_time(&pump, Duration::from_secs(3));

        assert_eq!(ui.get_page(), visit.kind);

        let idle = pass_time(&pump, WATCHED_FOR);

        println!(
            "{:?}: {} redraws, {} pixels in {WATCHED_FOR:?}",
            visit.kind, idle.redraws, idle.painted
        );

        if idle.redraws > visit.redraws {
            restless.push((visit.kind, idle.redraws));
        }
    }

    session.router.leave();

    assert!(
        restless.is_empty(),
        "pages that keep redrawing: {restless:?}"
    );
}

#[test]
fn media_pages_of_a_real_session_are_idle() {
    if runs_alone("media_pages_of_a_real_session_are_idle") {
        stays_idle(media_pages());
    }
}

#[test]
fn tool_pages_of_a_real_session_are_idle() {
    if runs_alone("tool_pages_of_a_real_session_are_idle") {
        stays_idle(tool_pages());
    }
}
