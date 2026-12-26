use std::cell::Cell;

use akaru_app::{
    SettingsTab,
    link::{PartySnapshot, RemoteCommand},
};
use akaru_stage::words::GREETING;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone, watch::press_control};
use crate::{LinkData, PageKind, PlayerTouch, VideoData, VideoFrostRect, navigation::Page};

const ALONE: &str = "pair";
const ANSWER: &str = "Pass the tea";
const TOGETHER: usize = 2;

pub(super) fn pair_with_a_computer(live: &Live) {
    let data = live.ui.global::<LinkData>();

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
}

fn plays_from_a_paired_computer(size: PhysicalSize) {
    let live = Live::new(size);
    let data = live.ui.global::<LinkData>();
    let video = live.ui.global::<VideoData>();

    pair_with_a_computer(&live);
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

fn pauses_and_plays_on_a_computer(size: PhysicalSize) {
    let live = Live::new(size);

    pair_with_a_computer(&live);

    assert!(live.named("Pause").is_none());

    live.session
        .runtime
        .block_on(live.stage.at_the_computer(async |computer| {
            let link = computer.active_link().unwrap();

            link.set_remote_enabled(true);
            link.set_peer_remote(link.devices()[0].id(), true).unwrap();
        }))
        .unwrap();

    for (button, command) in [
        ("Pause", RemoteCommand::Pause),
        ("Play", RemoteCommand::Play),
    ] {
        let heard = Cell::new(None);

        live.until("the buttons", || live.named(button).is_some());
        live.wait(super::MOVEMENT);
        live.take("live", "link-remote");
        live.press_named(button);
        live.until("the computer to hear it", || {
            let request = live
                .session
                .runtime
                .block_on(live.stage.at_the_computer(async |computer| {
                    computer.active_link().unwrap().next_remote()
                }))
                .flatten();

            if let Some(request) = request {
                heard.set(Some(request.command));
                request.complete(true);
            }

            heard.get() == Some(command)
        });
    }
}

fn party(live: &Live) -> PartySnapshot {
    live.session.runtime.block_on(live.stage.party()).unwrap()
}

fn join_a_party(live: &Live) {
    let data = live.ui.global::<LinkData>();
    let video = live.ui.global::<VideoData>();

    pair_with_a_computer(live);
    live.session
        .runtime
        .block_on(live.stage.host_a_party())
        .unwrap()
        .unwrap();
    live.press_named(&live.containing("arties"));
    live.until("the party", || live.named("Join").is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "party-offered");
    live.press_named("Join");
    live.until("the greeting", || {
        data.get_chat().iter().any(|said| said.message == GREETING)
    });
    live.until("the shared picture", || video.get_progress() > 0.0);
    live.wait(super::MOVEMENT);
    live.take("live", "party");
}

fn joins_a_party(size: PhysicalSize) {
    let live = Live::new(size);
    let data = live.ui.global::<LinkData>();
    let video = live.ui.global::<VideoData>();
    let blurs_the_film_under = |panel: &VideoFrostRect| {
        video
            .get_frost_regions()
            .iter()
            .any(|region| region == *panel)
    };

    join_a_party(&live);
    live.write("Write a message", ANSWER);
    live.press_named("Send");
    live.until("the answer at the computer", || {
        party(&live).chat.iter().any(|said| said.text == ANSWER)
    });
    live.wait(super::MOVEMENT);
    live.take("live", "party-answered");

    let chat = data.get_chat_frost();

    assert_eq!(party(&live).participant_count, TOGETHER);
    assert_eq!(chat.strength, 1.0);
    assert!(blurs_the_film_under(&chat));

    live.press_named("Hide chat");
    live.until("the end of the chat", || !data.get_chat_open());
    live.until("the clear film", || !blurs_the_film_under(&chat));
    live.wait(super::MOVEMENT);

    assert_eq!(data.get_chat_frost(), VideoFrostRect::default());

    press_control(&live, "Back");
    live.until("the page before", || live.ui.get_page() != PageKind::Player);
    live.until("the computer alone", || {
        party(&live).participant_count < TOGETHER
    });
}

fn writes_on_while_the_film_starts_over(size: PhysicalSize) {
    let live = Live::new(size);
    let router = &live.session.router;
    let touch = live.ui.global::<PlayerTouch>();
    let (beginning, end) = ANSWER.split_at(ANSWER.len() / 2);

    join_a_party(&live);
    live.write("Write a message", beginning);

    let before = touch.get_opened();

    router.start(router.current());
    live.until("the film once more", || touch.get_opened() != before);
    live.wait(super::MOVEMENT);
    live.write_on(end);

    assert_eq!(live.ui.global::<LinkData>().get_chat_input(), ANSWER);
}

#[test]
fn a_message_is_written_on_while_the_film_starts_over() {
    if runs_alone(ALONE, "a_message_is_written_on_while_the_film_starts_over") {
        writes_on_while_the_film_starts_over(PHONE);
    }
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

#[test]
fn a_phone_pauses_and_plays_on_a_paired_computer() {
    if runs_alone(ALONE, "a_phone_pauses_and_plays_on_a_paired_computer") {
        pauses_and_plays_on_a_computer(PHONE);
    }
}

#[test]
fn a_party_of_a_computer_is_joined_by_a_phone() {
    if runs_alone(ALONE, "a_party_of_a_computer_is_joined_by_a_phone") {
        joins_a_party(PHONE);
    }
}

#[test]
fn a_party_of_a_computer_is_joined_by_a_tablet() {
    if runs_alone(ALONE, "a_party_of_a_computer_is_joined_by_a_tablet") {
        joins_a_party(TABLET);
    }
}

#[test]
fn a_party_of_a_computer_is_joined_by_a_laid_tablet() {
    if runs_alone(ALONE, "a_party_of_a_computer_is_joined_by_a_laid_tablet") {
        joins_a_party(LAID_TABLET);
    }
}
