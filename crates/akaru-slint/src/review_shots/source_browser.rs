//! Native browser fixtures use only synthetic releases and local artwork.
use super::*;
use crate::{ReleaseFacts, StreamRow, StreamingData};

pub(super) fn set_releases(ui: &AppWindow, tab: i32) {
    let data = ui.global::<StreamingData>();
    data.set_tab(tab);
    data.set_cached_debrid(tab == 3);
    data.set_mapping_open(false);
    data.set_search_open(true);
    data.set_file_picker(false);
    data.set_smart_search(true);
    data.set_provider_index(0);
    data.set_providers(ModelRc::new(VecModel::from(vec![
        "Sample Library".into(),
        "Festival Archive".into(),
    ])));
    data.set_search_across(false);
    data.set_additional_providers(ModelRc::new(VecModel::from(vec![false, true])));
    data.set_query("Skyline Festival".into());
    data.set_resolution("1080p".into());
    let mut labels = Vec::new();
    let mut facts = Vec::new();
    let mut rows = Vec::new();
    for index in 0..16 {
        let batch = index % 4 == 1;
        let group = ["North Star", "Aurora", "Moonrise"][index % 3];
        let codec = if index % 3 == 0 { "HEVC" } else { "H.264" };
        let details = if batch { "01–12" } else { "07" };
        let seeders = 240 - index * 16;

        labels.push(
            if batch {
                "Several episodes"
            } else {
                "Episode 7"
            }
            .into(),
        );
        facts.push(ReleaseFacts {
            provider: "Sample Library".into(),
            group: group.into(),
            codec: codec.into(),
            audio: if index % 2 == 0 {
                "Dual audio"
            } else {
                "Original"
            }
            .into(),
            subtitles: "Multi subs".into(),
            resolution: "1080p".into(),
            size: if batch { "13.5 GB" } else { "1.3 GB" }.into(),
            date: format!("{} days ago", index + 2).into(),
            seeders: if seeders == 0 {
                "No seeders".into()
            } else {
                format!("{seeders} seeders").into()
            },
            batch,
            best: index == 0,
            ..Default::default()
        });
        rows.push(StreamRow {
            title: format!("[{group}] Skyline Festival – {details} (1080p) [{codec}]").into(),
            action: if tab == 3 { "Check and play" } else { "Play" }.into(),
            secondary: if tab == 3 {
                "Add and play"
            } else {
                "Download with debrid"
            }
            .into(),
            download: if tab == 3 {
                "Download with debrid"
            } else {
                "Download torrent"
            }
            .into(),
            ..Default::default()
        });
    }
    data.set_release_labels(ModelRc::new(VecModel::from(labels)));
    data.set_release_facts(ModelRc::new(VecModel::from(facts)));
    data.set_rows(ModelRc::new(VecModel::from(rows)));
}

#[test]
fn populated_browser_dispatches_visible_cards_and_masks_reused_names() {
    use slint::platform::PointerEventButton;

    let (pump, ui, _context) = review_window(1024, 640);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);
    let title = ui.global::<TitleData>();
    let settings = ui.global::<SettingsData>();
    let browser = ui.global::<StreamingData>();
    title.set_source_drawer(true);
    browser.set_available(true);
    browser.set_episode_number(7);
    browser.set_episode_count(12);
    browser.set_episode_image(still(126));
    set_releases(&ui, 2);
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let recorded = chosen.clone();
    browser.on_choose(move |index, secondary| recorded.borrow_mut().push((index, secondary)));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        pump.step();
    };
    pump.step();

    let page_top = ui.global::<ShellLayout>().get_page_top();

    click(585., page_top + 176.);
    assert_eq!(*chosen.borrow(), [(0, false)]);
    browser.set_focused_result(15);
    pump.step();
    pump.step();
    click(585., 560.);
    assert_eq!(*chosen.borrow(), [(0, false), (15, false)]);
    browser.set_busy(true);
    pump.step();
    click(585., 560.);
    assert_eq!(chosen.borrow().len(), 2, "busy rows must not play twice");

    // A replacement row can arrive after this episode becomes unseen.
    browser.set_busy(false);
    title.set_source_unseen(true);
    settings.set_hide_spoiler_titles(true);
    settings.set_hide_spoiler_thumbnails(true);
    let frame = || {
        pump.window.request_redraw();
        pump.step();
        pump.pixels.borrow().clone()
    };
    let masked = frame();
    let mut releases: Vec<_> = browser.get_rows().iter().collect();
    for row in &mut releases {
        row.title = "An unseen episode title".into();
    }
    browser.set_rows(ModelRc::new(VecModel::from(releases)));
    browser.set_episode_image(still(40));
    assert!(
        masked == frame(),
        "late release names or stills reached the browser"
    );
    settings.set_hide_spoiler_titles(false);
    assert!(masked != frame(), "names should reappear when revealed");

    // A provider with no availability lookup requires an explicit transfer
    // action. A generic card click must not start one.
    browser.set_tab(3);
    browser.set_cached_debrid(false);
    browser.set_focused_result(-1);
    pump.step();
    click(585., page_top + 176.);
    assert_eq!(chosen.borrow().len(), 2);
    click(935., page_top + 155.);
    assert_eq!(
        chosen.borrow().len(),
        3,
        "the explicit action should remain enabled"
    );
    browser.set_cached_debrid(true);
    pump.step();
    click(585., page_top + 176.);
    assert_eq!(chosen.borrow().len(), 4);
    assert_eq!(chosen.borrow().last(), Some(&(0, false)));
}

#[test]
fn setup_browser_previous_and_next_choose_the_target_episode() {
    use slint::platform::PointerEventButton;

    let (pump, ui, _context) = review_window(1024, 640);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);
    let title = ui.global::<TitleData>();
    title.set_header(TitleHeader {
        title: "Skyline Festival".into(),
        ..Default::default()
    });
    let browser = ui.global::<StreamingData>();
    browser.set_available(true);
    browser.set_tab(1);
    browser.set_needs_provider(true);
    browser.set_episode_number(7);
    browser.set_episode_count(12);
    title.set_source_drawer(true);
    let weak = ui.as_weak();
    browser.on_episode(move |episode| {
        weak.unwrap()
            .global::<StreamingData>()
            .set_episode_number(episode);
    });
    pump.step();
    let click = |x| {
        let position = LogicalPosition::new(x, 400.);
        let button = PointerEventButton::Left;
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        pump.step();
    };
    click(323.);
    assert_eq!(browser.get_episode_number(), 6);
    click(360.);
    assert_eq!(browser.get_episode_number(), 7);
    browser.set_episode_number(12);
    pump.step();
    click(360.);
    assert_eq!(browser.get_episode_number(), 12);
    browser.set_episode_number(1);
    pump.step();
    click(323.);
    assert_eq!(browser.get_episode_number(), 1);
}
