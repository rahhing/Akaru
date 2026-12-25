use akaru_app::{App, ProfileError, ProfilePin, SettingsTab};
use akaru_stage::{Service, words::SERIES};
use i_slint_core::lengths::LogicalSize;
use slint::{ComponentHandle, Model, PhysicalSize};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::{ANSWER, LAID_TABLET, Live, MOVEMENT, PHONE, SHORT_MOVEMENT, runs_alone, watch};
use crate::{
    LinkData, LinkPanel, NoticeData, PageKind, ProfilesData, SettingsData, SettingsPanel,
    VideoData, links, navigation::Page,
};

const ALONE: &str = "links";
const LOCKED: &str = "Kids";
const PIN: &str = "4271";
const TO_THE_NAME: f32 = 24.0;

struct System<'a> {
    live: &'a Live,
    links: UnboundedSender<String>,
}

impl<'a> System<'a> {
    fn of(live: &'a Live) -> Self {
        let (links, opened) = unbounded_channel();

        links::follow(&live.session.router, opened);

        Self { live, links }
    }

    fn opens(&self, link: &str) {
        self.links.send(link.to_owned()).unwrap();
    }

    fn hears(&self, sentence: &str) {
        let notices = self.live.ui.global::<NoticeData>();

        self.live.until(sentence, || {
            notices
                .get_toasts()
                .iter()
                .any(|notice| notice.heading == sentence)
        });
    }
}

fn opens_over_something_else(size: PhysicalSize) {
    let live = Live::new(size);
    let system = System::of(&live);
    let video = live.ui.global::<VideoData>();

    watch::sign_in(&live, Service::Jellyfin);
    watch::open_series(&live);

    let server = live.app.servers().unwrap()[0].id.clone();
    let film = |index: usize| format!("akaru://play?server={server}&id=film-{index}");
    let plays = || live.ui.get_page() == PageKind::Player && video.get_progress() > 0.01;

    system.opens("akaru://auto-downloader?tab=queue");
    live.until("the auto-downloader", || {
        live.ui.get_page() == PageKind::AutoDownloader
    });
    live.rest();
    live.take("live", "link-over-a-title");

    live.press_named("Back");
    live.until("the title again", || {
        live.ui.get_page() == PageKind::Title && live.named("Back").is_some()
    });

    system.opens("akaru://settings/../../etc/hosts");
    system.hears("This link leads to a page that doesn’t exist");
    live.wait(SHORT_MOVEMENT);
    live.take("live", "link-broken");

    assert_eq!(live.ui.get_page(), PageKind::Title);

    system.opens(&film(0));
    live.until("the film", plays);

    let first = video.get_episode_title();

    system.opens("akaru://play?server=&id=");
    live.live(ANSWER);

    assert!(plays());
    assert_eq!(video.get_episode_title(), first);

    system.opens(&film(1));
    live.until("the other film", || {
        plays() && video.get_episode_title() != first
    });

    assert_ne!(first, SERIES);

    system.opens("akaru://open");
    live.until("Home", || live.ui.get_page() == PageKind::Home);
}

async fn add_a_locked_profile(app: &App) -> Result<(), ProfileError> {
    let first = app.active_profile().unwrap().id;
    let locked = app.create_profile(LOCKED.into(), None).await?.id;

    app.switch_profile(locked, None).await?;
    app.finish_profile_setup().await.unwrap();
    app.set_profile_pin(Some(ProfilePin::new(PIN.into())))
        .await?;
    app.switch_profile(first, None).await?;

    Ok(())
}

fn asks_who_is_there(size: PhysicalSize) {
    let live = Live::new(size);
    let system = System::of(&live);
    let link = live.ui.global::<LinkData>();
    let profiles = live.ui.global::<ProfilesData>();
    let settings = live.ui.global::<SettingsData>();
    let active = || live.app.active_profile().unwrap().display_name;

    let before = active();

    live.session
        .runtime
        .block_on(live.stage.bring_a_computer())
        .unwrap();
    live.session
        .runtime
        .block_on(add_a_locked_profile(&live.app))
        .unwrap();
    live.start(Page::Home, PageKind::Profiles);
    live.press_named(&before);
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();

    let invite = live
        .session
        .runtime
        .block_on(live.stage.invite())
        .unwrap()
        .unwrap();
    let scanned = format!("akaru://link?invite={}", invite.scanned);

    system.opens(&format!("akaru://open?profile={LOCKED}"));
    system.hears("Open that profile first, then use the link again");
    live.rest();
    live.take("live", "link-to-a-locked-profile");

    assert_eq!(live.ui.get_page(), PageKind::Profiles);
    assert_eq!(active(), before);

    system.opens(&scanned);
    system.hears("Finish this first, then the invite opens");

    assert_eq!(live.ui.get_page(), PageKind::Profiles);
    assert!(!link.get_open());

    let circle = live.named(&format!("{LOCKED}, locked")).unwrap();

    live.press(
        circle.origin + LogicalSize::new(circle.width() / 2.0, circle.height() + TO_THE_NAME),
    );
    live.until("the question", || profiles.get_unlocking() >= 0);
    live.wait(MOVEMENT);
    live.write("Four digits", PIN);
    system.hears("Turn on Akaru Link first, then use the invite again");
    live.rest();
    live.take("live", "link-invite-while-off");

    assert_eq!(active(), LOCKED);
    assert_eq!(live.ui.get_page(), PageKind::Settings);
    assert_eq!(settings.get_panel(), SettingsPanel::Link);
    assert!(!link.get_open());
}

fn fills_in_an_invite(size: PhysicalSize) {
    let live = Live::new(size);
    let system = System::of(&live);
    let link = live.ui.global::<LinkData>();
    let invites = || {
        live.session
            .runtime
            .block_on(live.stage.invite())
            .unwrap()
            .unwrap()
    };

    live.session
        .runtime
        .block_on(live.stage.bring_a_computer())
        .unwrap();
    live.start(Page::Settings(SettingsTab::AkaruLink), PageKind::Settings);
    live.press_named("Use Akaru Link");
    live.until("Akaru Link", || live.app.active_link().is_some());
    live.session.router.open(Page::Home);
    live.rest();

    let typed = invites();

    system.opens(&format!("akaru://link?invite={}", typed.address));
    live.until("the invite", || link.get_open());
    live.wait(MOVEMENT);
    live.take("live", "link-invite-with-code");

    assert_eq!(link.get_panel(), LinkPanel::Join);
    assert_eq!(link.get_join_address(), typed.address);
    assert_eq!(link.get_join_code(), "");
    assert!(live.field("Pairing code").is_some());

    system.opens("akaru://link?invite=akaru-link:1:nothing");
    system.hears("This invite doesn’t work. Create a new one.");

    assert_eq!(link.get_join_address(), typed.address);

    let scanned = invites();

    system.opens(&scanned.scanned);
    live.until("the other invite", || {
        link.get_join_address() == scanned.scanned
    });
    live.live(MOVEMENT);
    live.wait(MOVEMENT);
    live.take("live", "link-invite");

    assert_eq!(link.get_panel(), LinkPanel::Join);
    assert!(live.field("Pairing code").is_none());
    assert_eq!(link.get_devices().row_count(), 0);

    live.press_named("Continue");
    live.until("the question", || live.named("Confirm device").is_some());

    assert_eq!(link.get_devices().row_count(), 0);

    live.press_named("Confirm device");
    live.until("the paired computer", || {
        link.get_devices().iter().any(|device| device.online)
    });
}

#[test]
fn a_link_opens_over_something_else_on_a_phone() {
    if runs_alone(ALONE, "a_link_opens_over_something_else_on_a_phone") {
        opens_over_something_else(PHONE);
    }
}

#[test]
fn a_link_opens_over_something_else_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_link_opens_over_something_else_on_a_laid_tablet") {
        opens_over_something_else(LAID_TABLET);
    }
}

#[test]
fn a_link_does_not_get_around_a_pin_on_a_phone() {
    if runs_alone(ALONE, "a_link_does_not_get_around_a_pin_on_a_phone") {
        asks_who_is_there(PHONE);
    }
}

#[test]
fn a_link_does_not_get_around_a_pin_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_link_does_not_get_around_a_pin_on_a_laid_tablet") {
        asks_who_is_there(LAID_TABLET);
    }
}

#[test]
fn an_invite_is_only_filled_in_on_a_phone() {
    if runs_alone(ALONE, "an_invite_is_only_filled_in_on_a_phone") {
        fills_in_an_invite(PHONE);
    }
}

#[test]
fn an_invite_is_only_filled_in_on_a_laid_tablet() {
    if runs_alone(ALONE, "an_invite_is_only_filled_in_on_a_laid_tablet") {
        fills_in_an_invite(LAID_TABLET);
    }
}
