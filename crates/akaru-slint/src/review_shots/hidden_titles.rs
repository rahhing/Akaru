use std::time::Duration;

use slint::{ComponentHandle, Model};

use super::{
    session::{in_its_own_process, load, offline_session, seed_pictures},
    step,
};
use crate::{
    AppWindow, BackdropSpotlightData, MetadataData, TitleMenu, navigation::Page, screenshot::Pump,
};

const MODULE: &str = "screenshot::review_shots::idle::hidden_titles";
const FRAME: Duration = Duration::from_millis(100);

fn runs_alone(test: &str) -> bool {
    in_its_own_process(&format!("{MODULE}::{test}"))
}

fn choose(ui: &AppWindow, id: i32, title: &str, label: &str) {
    ui.global::<TitleMenu>()
        .invoke_quick(0, id, title.into(), 400.0, 300.0);

    let menu = ui.global::<MetadataData>();
    let choice = menu
        .get_menu_items()
        .iter()
        .find(|item| item.label == label)
        .unwrap_or_else(|| panic!("no {label} for {title}"))
        .key;

    menu.invoke_pick(choice);
}

fn until(pump: &Pump, ready: impl Fn() -> bool) {
    load(pump, ready);
    for _ in 0..10 {
        step(pump, FRAME);
    }
}

#[test]
fn a_hidden_title_leaves_the_large_picture_until_it_is_shown_again() {
    if !runs_alone("a_hidden_title_leaves_the_large_picture_until_it_is_shown_again") {
        return;
    }

    let (pump, ui, session) = offline_session();

    seed_pictures(&session);

    for page in [Page::Home, Page::library("all")] {
        session.router.open(page.clone());

        let spotlight = ui.global::<BackdropSpotlightData>();

        until(&pump, || {
            !session.router.loading() && spotlight.get_count() > 1
        });

        let shown = spotlight.get_item();

        choose(&ui, shown.id, &shown.title, "Hide this title");
        until(&pump, || {
            ui.global::<TitleMenu>()
                .invoke_hidden(0, shown.id, shown.title.clone(), 0)
        });

        for index in 0..spotlight.get_count() {
            spotlight.invoke_choose(index);
            step(&pump, FRAME);

            assert_ne!(spotlight.get_item().id, shown.id, "{page:?} at {index}");
        }

        choose(&ui, shown.id, &shown.title, "Show this title");
        until(&pump, || {
            !ui.global::<TitleMenu>()
                .invoke_hidden(0, shown.id, shown.title.clone(), 0)
        });

        let titles = (0..spotlight.get_count())
            .map(|index| {
                spotlight.invoke_choose(index);
                step(&pump, FRAME);
                spotlight.get_item().id
            })
            .collect::<Vec<_>>();

        assert!(titles.contains(&shown.id), "{page:?}: {titles:?}");
    }
}
