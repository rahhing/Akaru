use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use slint::{
    ComponentHandle, Model, ModelRc,
    platform::{Key, WindowEvent},
};

use super::{super::Pump, find, profile, review_window};
use crate::{
    AccountsData, AppWindow, FocusState, Ids, LinkData, LinkDeviceRow, Motion, NoticeData,
    NoticeRow, OnboardingData, PageKind, ProfileCard, ProfilesData, ShellLayout, SignInData,
    SignInStep, Styles,
};

const WINDOW_BUTTONS: [&str; 3] = ["Minimize", "Maximize", "Close"];
const SMALLEST: (u32, u32) = (1024, 640);

fn press(pump: &Pump, ui: &AppWindow, text: impl Into<slint::SharedString>) {
    let text = text.into();

    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    pump.step();
}

fn settle(pump: &Pump) {
    for _ in 0..8 {
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(150));
        pump.step();
    }
}

fn picture(pump: &Pump) -> Vec<[u8; 3]> {
    pump.window.request_redraw();
    pump.step();
    pump.pixels
        .borrow()
        .iter()
        .map(|pixel| [pixel.r, pixel.g, pixel.b])
        .collect()
}

fn people(count: i32) -> Vec<ProfileCard> {
    (0..count)
        .map(|key| profile(key, "Hanna", key, false, key == 0))
        .collect()
}

fn show_people(ui: &AppWindow, count: i32) {
    ui.global::<ProfilesData>()
        .set_profiles(ModelRc::from(people(count).as_slice()));
}

#[test]
fn pages_without_the_bar_keep_the_window_buttons_clear_of_their_card() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);

    show_people(&ui, 3);
    ui.global::<SignInData>().set_step(SignInStep::Server);

    for page in [PageKind::SignIn, PageKind::Onboarding, PageKind::Profiles] {
        ui.set_page(page);
        settle(&pump);

        for button in WINDOW_BUTTONS {
            let highest = find::all_labelled(&ui, button)
                .into_iter()
                .min_by(|one, other| one.min_y().total_cmp(&other.min_y()))
                .unwrap();

            assert!(highest.min_y() >= 0. && highest.max_x() <= SMALLEST.0 as f32);
            assert!(highest.max_y() <= 60., "{button} sits too low");
        }
    }
}

#[test]
fn every_onboarding_step_keeps_its_way_forward_on_screen() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<OnboardingData>();

    ui.set_page(PageKind::Onboarding);

    for (step, label) in [
        (0, "Get started"),
        (1, "Continue"),
        (2, "Continue"),
        (3, "Skip for now"),
        (4, "Skip for now"),
        (5, "Go to Home"),
    ] {
        data.set_step(step);
        settle(&pump);

        let button = find::labelled(&ui, label);

        assert!(
            button.max_y() <= SMALLEST.1 as f32 - 24.,
            "step {step} hides {label}"
        );
        assert!(button.min_y() >= 60.);
    }
}

#[test]
fn the_first_start_picks_a_style_from_the_keyboard() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let styles = ui.global::<Styles>();
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let seen = chosen.clone();

    crate::styles::offer(&ui);
    styles.set_key("floating".into());
    styles.on_choose(move |key| seen.borrow_mut().push(key.to_string()));
    ui.set_page(PageKind::Onboarding);
    ui.global::<OnboardingData>().set_step(2);
    settle(&pump);

    press(&pump, &ui, Key::Tab);
    press(&pump, &ui, Key::RightArrow);
    press(&pump, &ui, Key::Return);

    let second = styles.get_options().row_data(1).unwrap().key;

    assert_eq!(*chosen.borrow(), [second.to_string()]);
}

#[test]
fn picker_rows_wrap_and_stay_centred_in_a_small_window() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<ProfilesData>();

    show_people(&ui, 8);
    ui.set_page(PageKind::Profiles);
    settle(&pump);

    let mut tiles = find::all_labelled(&ui, "Hanna");

    tiles.retain(|tile| tile.width() == tile.height());

    let add = find::labelled(&ui, "Add profile");
    let columns = usize::try_from(data.get_columns()).unwrap();
    let middle = SMALLEST.0 as f32 / 2.;

    let first_row = &tiles[..columns.min(tiles.len())];
    let left = first_row.first().unwrap().min_x();
    let right = first_row.last().unwrap().max_x();

    assert_eq!(tiles.len(), 8);
    assert!(((left + right) / 2. - middle).abs() <= 1.);
    assert!(tiles[columns].min_y() > tiles[0].max_y());

    let last_left = tiles[columns].min_x();

    assert!(((last_left + add.max_x()) / 2. - middle).abs() <= 1.);
}

#[test]
fn avatars_are_one_flat_colour_with_a_centred_letter() {
    let (pump, ui, _context) = review_window(1440, 900);

    ui.global::<ProfilesData>().set_profiles(ModelRc::from(
        [profile(1, "Hanna", 1, false, false)].as_slice(),
    ));
    ui.set_page(PageKind::Profiles);
    settle(&pump);

    let tile = find::labelled(&ui, "Hanna");
    let pixels = picture(&pump);
    let at = |x: f32, y: f32| pixels[y as usize * 1440 + x as usize];
    let centre = tile.center();
    let reach = tile.width() * 0.4;

    let fill = at(centre.x, centre.y - reach);

    for (x, y) in [(0., reach), (reach, 0.), (-reach, 0.)] {
        assert_eq!(at(centre.x + x, centre.y + y), fill);
    }

    let inside = |x: f32, y: f32| (x - centre.x).hypot(y - centre.y) < reach;
    let mut left = f32::MAX;
    let mut right = 0_f32;
    let mut top = f32::MAX;
    let mut bottom = 0_f32;

    for y in tile.min_y() as usize..tile.max_y() as usize {
        for x in tile.min_x() as usize..tile.max_x() as usize {
            let (x, y) = (x as f32, y as f32);

            if inside(x, y) && at(x, y) != fill {
                left = left.min(x);
                right = right.max(x + 1.);
                top = top.min(y);
                bottom = bottom.max(y + 1.);
            }
        }
    }

    assert!(((left + right) / 2. - centre.x).abs() <= 1.5);
    assert!(((top + bottom) / 2. - centre.y).abs() <= 2.5);
}

#[test]
fn four_digits_open_a_locked_profile_and_escape_closes_the_question() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<ProfilesData>();
    let unlocked = Rc::new(Cell::new(None));
    let cancelled = Rc::new(Cell::new(0));
    let seen = unlocked.clone();
    let count = cancelled.clone();

    data.on_unlock(move |index, pin| seen.set(Some((index, pin.len()))));
    data.on_cancel_pin(move || count.set(count.get() + 1));
    data.set_profiles(ModelRc::from(
        [profile(0, "Hanna", 0, true, false)].as_slice(),
    ));
    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Profiles);
    settle(&pump);
    data.set_unlocking(0);
    settle(&pump);
    for digit in ["1", "2", "3"] {
        press(&pump, &ui, digit);
    }

    assert_eq!(unlocked.get(), None);

    press(&pump, &ui, "4");

    assert_eq!(unlocked.get(), Some((0, 4)));

    press(&pump, &ui, Key::Escape);

    assert_eq!(cancelled.get(), 1);
}

#[test]
fn a_failed_quick_connect_says_so_and_offers_a_new_code() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<SignInData>();

    ui.set_page(PageKind::SignIn);
    data.set_step(SignInStep::QuickConnect);
    data.set_error("That code ran out.".into());
    settle(&pump);

    assert!(!find::all_labelled(&ui, "Get a new code").is_empty());

    data.set_error("".into());
    settle(&pump);

    assert!(find::all_labelled(&ui, "Get a new code").is_empty());
}

#[test]
fn start_pages_change_at_once_with_reduced_motion_and_then_rest() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let onboarding = ui.global::<OnboardingData>();

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_people(&ui, 3);

    for page in [PageKind::SignIn, PageKind::Profiles, PageKind::Onboarding] {
        ui.set_page(page);
        settle(&pump);

        assert!(!pump.window.has_active_animations());
    }

    onboarding.set_step(1);
    pump.step();
    pump.step();

    let changed = picture(&pump);

    settle(&pump);

    assert!(changed == picture(&pump));
    assert!(!pump.window.has_active_animations());

    ui.global::<ShellLayout>().set_reduced_motion(false);
    onboarding.set_step(2);
    pump.step();

    assert!(pump.window.has_active_animations());

    settle(&pump);

    assert!(!pump.window.has_active_animations());
}

#[test]
fn trackers_that_are_not_connected_leave_no_empty_section() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<AccountsData>();

    ui.set_page(PageKind::Accounts);
    data.set_trackers(ModelRc::default());
    settle(&pump);

    assert_eq!(data.get_trackers().row_count(), 0);

    let empty = picture(&pump);

    data.set_trackers(super::trackers());
    settle(&pump);

    assert!(empty != picture(&pump));
}

#[test]
fn a_focused_picker_tile_shows_its_ring() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let focus = ui.global::<FocusState>();

    show_people(&ui, 2);
    ui.set_page(PageKind::Profiles);
    settle(&pump);

    let resting = picture(&pump);

    focus.set_section(ui.global::<Ids>().get_profiles());
    focus.set_row(0);
    focus.set_index(1);
    focus.set_visible(true);
    settle(&pump);

    assert!(resting != picture(&pump));
}

#[test]
fn a_long_list_of_notifications_stays_inside_its_panel() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<NoticeData>();

    ui.set_page(PageKind::Libraries);
    data.set_active_id(0);
    data.set_cooldown("Available again in 48s".into());
    data.set_open(true);

    let below = |heading: &str| {
        let notice = NoticeRow {
            heading: heading.into(),
            link: true,
            ..Default::default()
        };

        data.set_history(ModelRc::from(vec![notice; 20].as_slice()));
        settle(&pump);

        let panel = find::all_labelled(&ui, "Notifications")
            .into_iter()
            .max_by(|one, other| one.height().total_cmp(&other.height()))
            .unwrap();
        let first = (panel.max_y().ceil() as u32 + 1) * SMALLEST.0;

        assert!(panel.height() > 300.);
        assert!(panel.max_y() < SMALLEST.1 as f32 - 40.);

        picture(&pump).split_off(first as usize)
    };

    let short = below("Hi");
    let long = below("A completely different message");

    assert!(short == long, "a notice is drawn under the panel");
}

#[test]
fn unpairing_a_device_asks_first() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let data = ui.global::<LinkData>();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let seen = actions.clone();

    data.on_action(move |name, index| seen.borrow_mut().push((name.to_string(), index)));
    data.set_devices(ModelRc::from(
        [LinkDeviceRow {
            index: 4,
            name: "Phone".into(),
            detail: "Offline".into(),
            ..Default::default()
        }]
        .as_slice(),
    ));
    data.set_open(true);
    settle(&pump);
    find::click_labelled(&pump, &ui, "Unpair device");
    settle(&pump);

    assert!(actions.borrow().is_empty());

    find::click_labelled(&pump, &ui, "Unpair it");

    assert_eq!(*actions.borrow(), [("revoke".to_string(), 4)]);
}

#[test]
fn a_new_person_can_type_a_name_and_an_address_without_clicking_first() {
    let (pump, ui, _context) = review_window(SMALLEST.0, SMALLEST.1);
    let onboarding = ui.global::<OnboardingData>();
    let sign_in = ui.global::<SignInData>();

    ui.set_page(PageKind::Onboarding);
    onboarding.set_name("".into());
    onboarding.set_step(1);
    settle(&pump);
    press(&pump, &ui, "H");

    assert_eq!(onboarding.get_name(), "H");

    ui.set_page(PageKind::SignIn);
    sign_in.set_server_url("".into());
    sign_in.set_step(SignInStep::Server);
    settle(&pump);
    press(&pump, &ui, "h");

    assert_eq!(sign_in.get_server_url(), "h");
}
