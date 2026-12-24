use akaru_app::SettingsTab;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone, watch::press_control};
use crate::{LinkData, PageKind, VideoData, navigation::Page};

const ALONE: &str = "pair";

fn plays_from_a_paired_computer(size: PhysicalSize) {
    let live = Live::new(size);
    let data = live.ui.global::<LinkData>();
    let video = live.ui.global::<VideoData>();

    live.session
        .runtime
        .block_on(live.stage.bring_a_computer())
        .unwrap();
    live.start(Page::Settings(SettingsTab::AkaruLink), PageKind::Settings);
    live.press_named("Use Akaru Link");
    live.until("Akaru Link", || live.app.active_link().is_some());
    live.rest();
    live.take("live", "link-settings");
    live.session.router.open(Page::Home);
    live.rest();
    live.show_places(true);
    live.press_named("Akaru Link");
    live.until("the sheet", || data.get_open());
    live.wait(super::MOVEMENT);
    live.take("live", "link");

    let invite = live
        .session
        .runtime
        .block_on(live.stage.invite())
        .unwrap()
        .unwrap();

    live.press_named("Join an invite");
    live.write("Invite address", &invite.address);
    live.write("Pairing code", &invite.code);
    live.take("live", "link-join");
    live.press_named("Continue");
    live.until("the question", || live.named("Confirm device").is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "link-confirm");
    live.press_named("Confirm device");
    live.until("the paired computer", || {
        data.get_devices().iter().any(|device| device.online)
    });
    live.wait(super::MOVEMENT);
    live.take("live", "link-paired");
    live.press_named("Library");
    live.until("the shared film", || data.get_files().row_count() == 1);
    live.wait(super::MOVEMENT);
    live.take("live", "link-library");
    live.press_named(&live.starting("Play"));
    live.until("the film", || {
        live.ui.get_page() == PageKind::Player && video.get_progress() > 0.02
    });
    live.wait(super::SHORT_MOVEMENT);
    live.take("live", "link-player");
    press_control(&live, "Back");
    live.until("the page before", || live.ui.get_page() != PageKind::Player);
}

#[test]
fn a_paired_computer_shares_its_library_with_a_phone() {
    if runs_alone(ALONE, "a_paired_computer_shares_its_library_with_a_phone") {
        plays_from_a_paired_computer(PHONE);
    }
}

#[test]
fn a_paired_computer_shares_its_library_with_a_tablet() {
    if runs_alone(ALONE, "a_paired_computer_shares_its_library_with_a_tablet") {
        plays_from_a_paired_computer(TABLET);
    }
}

#[test]
fn a_paired_computer_shares_its_library_with_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "a_paired_computer_shares_its_library_with_a_laid_tablet",
    ) {
        plays_from_a_paired_computer(LAID_TABLET);
    }
}
