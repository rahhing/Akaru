use slint::{ComponentHandle, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone};
use crate::{PageKind, ProfilesData, navigation::Page};

const ALONE: &str = "guard";

fn open_profile(live: &Live, name: &str) {
    if live.named(name).is_none() {
        live.show_places(true);
    }
    live.press_named(name);
}

fn locks_a_profile(size: PhysicalSize) {
    let live = Live::new(size);
    let profiles = live.ui.global::<ProfilesData>();

    live.start(Page::Home, PageKind::Home);

    let name = profiles.get_current().name.to_string();

    open_profile(&live, &name);
    live.press_named("Edit profile");
    live.until("the editor", || profiles.get_editor_open());
    live.write("Four digits", "4271");
    live.press_named("Set PIN");
    live.until("the lock", || profiles.get_current().locked);
    live.wait(super::MOVEMENT);
    live.take("live", "profile-editor");
    live.press_named("Done");
    live.until("the closed editor", || !profiles.get_editor_open());
    open_profile(&live, &name);
    live.press_named("Switch profile");
    live.until("the profiles", || live.ui.get_page() == PageKind::Profiles);
    live.rest();
    live.press_named(&format!("{name}, locked"));
    live.until("the question", || profiles.get_unlocking() >= 0);
    live.wait(super::MOVEMENT);
    live.take("live", "pin");
    live.write("Four digits", "1111");
    live.until("the refusal", || !profiles.get_notice().is_empty());

    assert_eq!(live.ui.get_page(), PageKind::Profiles);

    live.wait(super::MOVEMENT);
    live.write("Four digits", "4271");
    live.until("Home", || live.ui.get_page() == PageKind::Home);
}

#[test]
fn a_pin_guards_a_profile_on_a_phone() {
    if runs_alone(ALONE, "a_pin_guards_a_profile_on_a_phone") {
        locks_a_profile(PHONE);
    }
}

#[test]
fn a_pin_guards_a_profile_on_a_tablet() {
    if runs_alone(ALONE, "a_pin_guards_a_profile_on_a_tablet") {
        locks_a_profile(TABLET);
    }
}

#[test]
fn a_pin_guards_a_profile_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_pin_guards_a_profile_on_a_laid_tablet") {
        locks_a_profile(LAID_TABLET);
    }
}
