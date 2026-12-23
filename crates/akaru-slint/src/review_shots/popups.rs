use std::{cell::RefCell, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, LogicalPosition, ModelRc, Rgb8Pixel, SharedString,
    platform::{PointerEventButton, WindowEvent},
};

use super::{super::FRAME, Pump, review_window, strings};
use crate::{
    AccountsData, AppWindow, BookReaderData, DiscoverControls, DownloadsData, ExtensionsData,
    HomeData, InboxChange, InboxPreview, LinkData, LiveTvData, MangaData, MangaReaderData,
    MatchInboxData, MetadataData, Motion, MusicData, MyListsData, NavState, NavigationEdge,
    NoticeData, NovelsData, PageKind, PlaybackFailure, ProfilesData, RewatchData, ScheduleData,
    SeerrData, SettingControl, SettingRow, SettingsData, SettingsPanel, ShellLayout, Tip,
    TitleData, TitleMenu, TtsData, TtsPanel, VideoData, VideoMenuKind, WatchOrderData,
    pages::settings::present,
    styles::{self, STYLES},
};

const EARLY: Duration = Duration::from_millis(60);
const CARET_PIXELS: usize = 60;
const SETTLED: Duration = Duration::from_secs(2);

struct Surface {
    name: &'static str,
    page: PageKind,
    show: fn(&AppWindow, bool),
}

fn text(shown: bool, value: &str) -> SharedString {
    if shown {
        value.into()
    } else {
        SharedString::new()
    }
}

macro_rules! surfaces {
    ($($name:literal, $page:ident, |$ui:ident, $open:ident| $show:expr;)*) => {
        &[$(Surface {
            name: $name,
            page: PageKind::$page,
            show: |$ui, $open| { $show; },
        }),*]
    };
}

const SURFACES: &[Surface] = surfaces! {
    "profile menu", Home, |ui, open| ui.global::<ProfilesData>().set_menu_open(open);
    "profile editor", Home, |ui, open| ui.global::<ProfilesData>().set_editor_open(open);
    "title menu", Home, |ui, open| ui.global::<TitleMenu>().set_open(open);
    "metadata editor", Home, |ui, open| ui.global::<MetadataData>().set_editor_open(open);
    "match sheet", Home, |ui, open| ui.global::<MetadataData>().set_match_open(open);
    "notifications", Home, |ui, open| ui.global::<NoticeData>().set_open(open);
    "request sheet", Home, |ui, open| ui.global::<SeerrData>().set_sheet_open(open);
    "link", Home, |ui, open| ui.global::<LinkData>().set_open(open);
    "link trigger", Home, |ui, open| ui.global::<LinkData>().set_party(text(open, "Friday"));
    "playback failure", Home, |ui, open| ui.global::<PlaybackFailure>().set_visible(open);
    "rewatch", Home, |ui, open| ui.global::<RewatchData>().set_ticket(i32::from(open));
    "loading", Home, |ui, open| ui.set_route_loading(open);
    "navigation menu", Home, |ui, open| ui.global::<NavState>().set_more_open(open);
    "home tools", Home, |ui, open| ui.global::<HomeData>().set_actions_open(open);
    "licence", Settings, |ui, open| {
        ui.global::<SettingsData>().set_license(text(open, "Licence text"))
    };
    "debrid account", Settings, |ui, open| {
        ui.global::<SettingsData>().set_streaming_login(open)
    };
    "torrent client", Settings, |ui, open| {
        ui.global::<SettingsData>().set_torrent_client_edit(open)
    };
    "listening settings", Settings, |ui, open| {
        ui.global::<TtsData>().set_panel(if open { TtsPanel::Settings } else { TtsPanel::Closed })
    };
    "live tv dialog", LiveTv, |ui, open| ui.global::<LiveTvData>().set_dialog(i32::from(open));
    "novel picker", Novels, |ui, open| ui.global::<NovelsData>().set_picker_open(open);
    "extension details", Extensions, |ui, open| {
        ui.global::<ExtensionsData>().set_detail_open(open)
    };
    "extension repositories", Extensions, |ui, open| {
        ui.global::<ExtensionsData>().set_modal(text(open, "repository"))
    };
    "extension consent", Extensions, |ui, open| {
        ui.global::<ExtensionsData>().set_modal(text(open, "consent"))
    };
    "download settings", Downloads, |ui, open| {
        ui.global::<DownloadsData>().set_settings_open(open)
    };
    "sync rule", Downloads, |ui, open| ui.global::<DownloadsData>().set_editing_rule(open);
    "schedule settings", Schedule, |ui, open| {
        ui.global::<ScheduleData>().set_settings_open(open)
    };
    "calendar day", Schedule, |ui, open| {
        ui.global::<ScheduleData>().set_day_modal_open(open)
    };
    "list filters", MyLists, |ui, open| ui.global::<MyListsData>().set_filters_open(open);
    "list editor", MyLists, |ui, open| ui.global::<MyListsData>().set_editing(open);
    "list menu", MyLists, |ui, open| ui.global::<MyListsData>().set_menu_open(open);
    "discover sources", Discover, |ui, open| {
        ui.global::<DiscoverControls>().set_provider_open(open)
    };
    "tracker token", Accounts, |ui, open| {
        ui.global::<AccountsData>().set_flow(if open { 2 } else { 0 })
    };
    "match preview", MatchInbox, |ui, open| {
        ui.global::<InboxPreview>()
            .set_changes(if open {
                ModelRc::from([InboxChange::default()].as_slice())
            } else {
                ModelRc::default()
            })
    };
    "match folders", MatchInbox, |ui, open| {
        ui.global::<MatchInboxData>().set_manage_roots(open)
    };
    "profile PIN", Profiles, |ui, open| {
        ui.global::<ProfilesData>().set_unlocking(if open { 0 } else { -1 })
    };
    "title sources", Title, |ui, open| ui.global::<TitleData>().set_source_drawer(open);
    "title alert", Title, |ui, open| ui.global::<TitleData>().set_alert_open(open);
    "episode details", Title, |ui, open| {
        ui.global::<TitleData>().set_episode_info_open(open)
    };
    "watch order", Title, |ui, open| ui.global::<WatchOrderData>().set_open(open);
    "manga source", MangaTitle, |ui, open| ui.global::<MangaData>().set_source_menu(open);
    "manga match", MangaTitle, |ui, open| ui.global::<MangaData>().set_match_open(open);
    "manga pages", MangaReader, |ui, open| {
        ui.global::<MangaReaderData>().set_menu(i32::from(open))
    };
    "manga settings", MangaReader, |ui, open| {
        ui.global::<MangaReaderData>().set_controls(open)
    };
    "manga status", MangaReader, |ui, open| {
        ui.global::<MangaReaderData>().set_status(text(open, "Loading pages"))
    };
    "book contents", BookReader, |ui, open| {
        ui.global::<BookReaderData>().set_contents_open(open)
    };
    "book settings", BookReader, |ui, open| ui.global::<BookReaderData>().set_options(open);
    "book status", BookReader, |ui, open| {
        ui.global::<BookReaderData>().set_status(text(open, "Opening the book"))
    };
    "player menu", Player, |ui, open| {
        ui.global::<VideoData>()
            .set_menu(if open { VideoMenuKind::Subtitles } else { VideoMenuKind::None })
    };
    "player message", Player, |ui, open| {
        ui.global::<VideoData>().set_toast(text(open, "Subtitles off"))
    };
    "skip button", Player, |ui, open| {
        ui.global::<VideoData>().set_skip_label(text(open, "Skip intro"))
    };
    "next episode", Player, |ui, open| {
        ui.global::<VideoData>().set_up_next(text(open, "Episode 5"))
    };
    "music queue", Music, |ui, open| {
        let music = ui.global::<MusicData>();

        music.set_visible(true);
        music.set_expanded(true);
        music.set_queue_open(open);
    };
};

struct Stage<'a> {
    pump: &'a Pump,
    ui: &'a AppWindow,
}

impl Stage<'_> {
    fn picture(&self) -> Vec<Rgb8Pixel> {
        self.pump.window.request_redraw();
        self.pump.step();
        self.pump.pixels.borrow().clone()
    }

    fn early(&self) -> Vec<Rgb8Pixel> {
        self.after(EARLY - FRAME * 3)
    }

    fn after(&self, wait: Duration) -> Vec<Rgb8Pixel> {
        self.pump.clock.set(self.pump.clock.get() + wait);
        self.pump.step();
        self.picture()
    }

    fn turn_to(&self, page: PageKind) {
        if self.ui.get_page() != page {
            self.ui.set_page(page);
        }

        for _ in 0..4 {
            self.after(SETTLED);
        }
    }

    fn repaints(&self) -> bool {
        slint::platform::update_timers_and_animations();
        self.pump.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.pump.pixels.borrow_mut(), self.pump.width);
        })
    }
}

fn only_a_caret(before: &[Rgb8Pixel], after: &[Rgb8Pixel]) -> bool {
    let changed = before
        .iter()
        .zip(after)
        .filter(|(before, after)| before != after)
        .count();

    changed <= CARET_PIXELS
}

fn changed_area(before: &[Rgb8Pixel], after: &[Rgb8Pixel], width: usize) -> String {
    let places = before
        .iter()
        .zip(after)
        .enumerate()
        .filter(|(_, (before, after))| before != after)
        .map(|(index, _)| (index % width, index / width))
        .collect::<Vec<_>>();
    let range = |values: Vec<usize>| (values.iter().min().copied(), values.iter().max().copied());

    format!(
        "{} pixels, x {:?}, y {:?}",
        places.len(),
        range(places.iter().map(|place| place.0).collect()),
        range(places.iter().map(|place| place.1).collect()),
    )
}

fn report(kind: &str, failures: &[String]) {
    assert!(failures.is_empty(), "{kind}:\n{}", failures.join("\n"));
}

#[test]
fn every_surface_opens_and_closes_on_the_next_frame_with_reduced_motion() {
    let (pump, ui, _context) = review_window(1024, 640);

    let stage = Stage {
        pump: &pump,
        ui: &ui,
    };
    let mut failures = Vec::new();

    styles::apply(&ui, &STYLES[0]);
    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    ui.global::<ShellLayout>().set_reduced_motion(true);

    for surface in SURFACES {
        stage.turn_to(surface.page);

        let closed = stage.picture();

        (surface.show)(&ui, true);
        pump.step();

        let opened = stage.picture();
        let rested = stage.after(SETTLED);

        (surface.show)(&ui, false);
        pump.step();

        let gone = stage.picture();
        let settled = stage.after(SETTLED);

        let drift = changed_area(&opened, &rested, pump.width);
        let remains = changed_area(&gone, &settled, pump.width);

        for (fault, holds) in [
            ("does not appear", opened != closed),
            (
                "keeps changing after it opened",
                only_a_caret(&opened, &rested),
            ),
            ("is not gone on the next frame", gone == settled),
        ] {
            if !holds {
                failures.push(format!(
                    "{}: {fault} (open {drift}; closed {remains})",
                    surface.name
                ));
            }
        }
    }

    report("reduced motion", &failures);
}

#[test]
fn every_surface_fades_in_and_out_and_then_rests() {
    let (pump, ui, _context) = review_window(1024, 640);

    let stage = Stage {
        pump: &pump,
        ui: &ui,
    };
    let mut failures = Vec::new();

    styles::apply(&ui, &STYLES[0]);
    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);

    for surface in SURFACES {
        stage.turn_to(surface.page);

        let closed = stage.picture();

        (surface.show)(&ui, true);
        pump.step();

        let opening = stage.early();
        let opened = {
            stage.after(SETTLED);
            stage.after(SETTLED)
        };
        let moving = pump.window.has_active_animations();
        let repainting = stage.repaints();

        (surface.show)(&ui, false);
        pump.step();

        let closing = stage.early();
        let gone = {
            stage.after(SETTLED);
            stage.after(SETTLED)
        };

        for (fault, holds) in [
            ("is not visible 60 ms after opening", opening != closed),
            ("is fully open 60 ms after opening", opening != opened),
            ("still animates at rest", !moving),
            ("still repaints at rest", !repainting),
            ("is cut off when it closes", closing != gone),
            ("ignores closing for 60 ms", closing != opened),
        ] {
            if !holds {
                failures.push(format!("{}: {fault}", surface.name));
            }
        }
    }

    report("motion", &failures);
}

#[test]
fn a_tooltip_waits_and_then_fades() {
    let (pump, ui, _context) = review_window(1024, 640);

    let stage = Stage {
        pump: &pump,
        ui: &ui,
    };
    let tip = ui.global::<Tip>();

    styles::apply(&ui, &STYLES[0]);
    ui.global::<Motion>().set_live(true);
    stage.turn_to(PageKind::Home);

    let closed = stage.picture();

    tip.set_x(300.);
    tip.set_y(300.);
    tip.set_text("Open downloads".into());
    tip.set_open(true);
    pump.step();
    stage.after(Duration::from_millis(280));

    let opening = stage.early();
    let opened = stage.after(SETTLED);

    tip.set_open(false);
    pump.step();

    let closing = stage.early();

    assert!(opening != closed && opening != opened);
    assert!(closing != opened && closing != closed);
}

struct Slider {
    left: f32,
    right: f32,
    y: f32,
}

fn send(ui: &AppWindow, pump: &Pump, event: WindowEvent) {
    ui.window().dispatch_event(event);
    pump.step();
}

fn drag(ui: &AppWindow, pump: &Pump, from: LogicalPosition, to: LogicalPosition) {
    let button = PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position: from },
        WindowEvent::PointerPressed {
            position: from,
            button,
        },
        WindowEvent::PointerMoved { position: to },
        WindowEvent::PointerReleased {
            position: to,
            button,
        },
    ] {
        send(ui, pump, event);
    }
}

fn find_slider(ui: &AppWindow, pump: &Pump, changes: &RefCell<Vec<String>>) -> Slider {
    let mut hits = Vec::new();

    for y in (80..600).step_by(12) {
        for x in (300..1000).step_by(20) {
            let position = LogicalPosition::new(x as f32, y as f32);

            drag(ui, pump, position, position);
            if !changes.borrow_mut().drain(..).as_slice().is_empty() {
                hits.push(position);
            }
        }
        if !hits.is_empty() {
            break;
        }
    }

    let first = hits.first().expect("the settings page shows a slider");
    let last = hits.last().unwrap();

    Slider {
        left: first.x,
        right: last.x,
        y: first.y,
    }
}

#[test]
fn an_amount_follows_the_pointer_and_saves_once_on_release() {
    let (pump, ui, _context) = review_window(1024, 640);
    let settings = ui.global::<SettingsData>();
    let changes = Rc::new(RefCell::new(Vec::new()));
    let saved = changes.clone();
    let options = (0..=10).map(|value| value.to_string()).collect::<Vec<_>>();
    let options = options.iter().map(String::as_str).collect::<Vec<_>>();
    let button = PointerEventButton::Left;

    settings.on_change(move |_, value| saved.borrow_mut().push(value.to_string()));
    ui.set_page(PageKind::Settings);
    present(
        &ui,
        SettingsPanel::Appearance,
        vec![SettingRow {
            id: "test.amount".into(),
            label: "Amount".into(),
            kind: SettingControl::Amount,
            options: strings(&options),
            selected: 4,
            ..Default::default()
        }],
    );
    for _ in 0..20 {
        pump.step();
    }

    let slider = find_slider(&ui, &pump, &changes);
    let start = LogicalPosition::new(slider.left, slider.y);
    let end = LogicalPosition::new(slider.right, slider.y);

    drag(&ui, &pump, start, end);

    assert_eq!(changes.borrow_mut().split_off(0), ["10"]);

    drag(&ui, &pump, end, start);

    assert_eq!(changes.borrow_mut().split_off(0), ["0"]);

    send(
        &ui,
        &pump,
        WindowEvent::PointerPressed {
            position: start,
            button,
        },
    );
    send(&ui, &pump, WindowEvent::PointerMoved { position: end });

    assert!(changes.borrow().is_empty());

    send(
        &ui,
        &pump,
        WindowEvent::PointerReleased {
            position: end,
            button,
        },
    );

    assert_eq!(changes.borrow().as_slice(), ["10"]);
}
