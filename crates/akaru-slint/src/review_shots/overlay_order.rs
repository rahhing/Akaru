use slint::platform::Key;

use super::*;
use crate::{
    FieldFocus, FocusState, Ids, LinkData, MetadataData, NavState, NavigationEdge, NoticeData,
    PlaybackFailure, RewatchData, Router, ShellLayout, SpotlightData, TitleMenu, TtsData, TtsPanel,
};

pub(super) struct Overlay {
    pub name: &'static str,
    pub open: fn(&AppWindow),
    pub is_open: fn(&AppWindow) -> bool,
}

pub(super) const FRONT_TO_BACK: [Overlay; 11] = [
    Overlay {
        name: "more menu",
        open: |ui| ui.global::<NavState>().set_more_open(true),
        is_open: |ui| ui.global::<NavState>().get_more_open(),
    },
    Overlay {
        name: "profile menu",
        open: |ui| ui.global::<ProfilesData>().set_menu_open(true),
        is_open: |ui| ui.global::<ProfilesData>().get_menu_open(),
    },
    Overlay {
        name: "read aloud",
        open: |ui| ui.global::<TtsData>().set_panel(TtsPanel::Voices),
        is_open: |ui| ui.global::<TtsData>().get_panel() != TtsPanel::Closed,
    },
    Overlay {
        name: "rewatch",
        open: |ui| ui.global::<RewatchData>().set_ticket(7),
        is_open: |ui| ui.global::<RewatchData>().get_ticket() != 0,
    },
    Overlay {
        name: "playback failure",
        open: |ui| ui.global::<PlaybackFailure>().set_visible(true),
        is_open: |ui| ui.global::<PlaybackFailure>().get_visible(),
    },
    Overlay {
        name: "notices",
        open: |ui| ui.global::<NoticeData>().set_open(true),
        is_open: |ui| ui.global::<NoticeData>().get_open(),
    },
    Overlay {
        name: "link",
        open: |ui| ui.global::<LinkData>().set_open(true),
        is_open: |ui| ui.global::<LinkData>().get_open(),
    },
    Overlay {
        name: "title menu",
        open: |ui| ui.global::<TitleMenu>().set_open(true),
        is_open: |ui| ui.global::<TitleMenu>().get_open(),
    },
    Overlay {
        name: "metadata match",
        open: |ui| ui.global::<MetadataData>().set_match_open(true),
        is_open: |ui| ui.global::<MetadataData>().get_match_open(),
    },
    Overlay {
        name: "metadata editor",
        open: |ui| ui.global::<MetadataData>().set_editor_open(true),
        is_open: |ui| ui.global::<MetadataData>().get_editor_open(),
    },
    Overlay {
        name: "spotlight",
        open: |ui| ui.global::<SpotlightData>().set_open(true),
        is_open: |ui| ui.global::<SpotlightData>().get_open(),
    },
];

fn open_names(ui: &AppWindow) -> Vec<&'static str> {
    FRONT_TO_BACK
        .iter()
        .filter(|overlay| (overlay.is_open)(ui))
        .map(|overlay| overlay.name)
        .collect()
}

fn overlay(name: &str) -> &'static Overlay {
    FRONT_TO_BACK
        .iter()
        .find(|overlay| overlay.name == name)
        .unwrap()
}

fn press(ui: &AppWindow, key: Key, repeat: bool) -> bool {
    ui.invoke_key(key.into(), repeat, false, false, false, false)
}

fn with_router(check: impl FnOnce(&AppWindow, &Router)) {
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();

    let handle = ui.as_weak();

    ui.global::<TtsData>().on_command(move |command, _| {
        if command == "close" {
            handle
                .unwrap()
                .global::<TtsData>()
                .set_panel(TtsPanel::Closed);
        }
    });

    let handle = ui.as_weak();

    ui.global::<RewatchData>().on_answer(move |_, _| {
        handle.unwrap().global::<RewatchData>().set_ticket(0);
    });

    let profiles = ui.global::<ProfilesData>();

    pump.settle(|| profiles.get_current().current);
    session
        .router
        .start(Page::Settings(akaru_app::SettingsTab::Appearance));

    check(&ui, &session.router);
}

#[test]
fn escape_closes_open_overlays_from_front_to_back() {
    with_router(|ui, router| {
        let page = router.current();

        for overlay in &FRONT_TO_BACK {
            (overlay.open)(ui);
        }

        for closed in 1..=FRONT_TO_BACK.len() {
            let expected: Vec<_> = FRONT_TO_BACK[closed..]
                .iter()
                .map(|overlay| overlay.name)
                .collect();

            assert!(press(ui, Key::Escape, false));
            assert_eq!(open_names(ui), expected);
        }

        assert_eq!(router.current(), page);
    });
}

#[test]
fn an_open_spotlight_keeps_the_keys_from_the_more_menu_behind_it() {
    with_router(|ui, _| {
        let ids = ui.global::<Ids>();
        let focus = ui.global::<FocusState>();
        let spotlight = ui.global::<SpotlightData>();
        let more = ui.global::<NavState>();

        ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
        focus.set_visible(true);
        focus.set_section(ids.get_rail());
        focus.set_item(ids.get_more());
        spotlight.set_open(true);
        press(ui, Key::DownArrow, false);

        assert!(!more.get_more_open());

        spotlight.set_open(false);
        press(ui, Key::DownArrow, false);

        assert!(more.get_more_open());
    });
}

#[test]
fn a_held_escape_stays_with_the_sheets_that_ask_for_an_answer() {
    with_router(|ui, _| {
        for name in ["read aloud", "rewatch", "playback failure"] {
            (overlay("notices").open)(ui);
            (overlay(name).open)(ui);

            assert!(press(ui, Key::Escape, true));
            assert_eq!(open_names(ui), [name, "notices"]);
            assert!(press(ui, Key::Escape, false));
            assert_eq!(open_names(ui), ["notices"]);
        }
    });
}

#[test]
fn link_and_metadata_leave_other_keys_to_their_text_fields() {
    with_router(|ui, _| {
        for name in ["link", "title menu", "metadata match", "metadata editor"] {
            (overlay(name).open)(ui);

            assert!(!press(ui, Key::DownArrow, false));
            assert_eq!(open_names(ui), [name]);
            assert!(press(ui, Key::Escape, false));
            assert!(open_names(ui).is_empty());
        }
    });
}

#[test]
fn typing_in_the_open_chat_keeps_escape_from_everything_behind_it() {
    with_router(|ui, _| {
        ui.global::<LinkData>().set_chat_open(true);
        ui.global::<FieldFocus>().set_editing(true);
        (overlay("notices").open)(ui);
        (overlay("metadata editor").open)(ui);

        assert!(press(ui, Key::Escape, false));
        assert_eq!(open_names(ui), ["metadata editor"]);
        assert!(!press(ui, Key::Escape, false));
        assert_eq!(open_names(ui), ["metadata editor"]);

        ui.global::<FieldFocus>().set_editing(false);

        assert!(press(ui, Key::Escape, false));
        assert!(open_names(ui).is_empty());
    });
}

#[test]
fn the_notice_shortcut_works_over_link_but_not_over_a_playback_failure() {
    with_router(|ui, _| {
        let notice_shortcut = || ui.invoke_key("n".into(), false, false, false, true, false);

        (overlay("link").open)(ui);

        assert!(notice_shortcut());
        assert_eq!(open_names(ui), ["notices", "link"]);
        assert!(notice_shortcut());
        assert_eq!(open_names(ui), ["link"]);

        (overlay("playback failure").open)(ui);

        assert!(notice_shortcut());
        assert_eq!(open_names(ui), ["playback failure", "link"]);
    });
}
