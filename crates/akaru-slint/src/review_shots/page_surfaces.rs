use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{App, BookSettings, LiveTvTab, MyListsTab};
use akaru_focus::{Direction, Target};
use i_slint_core::accessibility::nearest_accessible_item;
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, VecModel,
    platform::{Key, WindowEvent},
    private_unstable_api::re_exports::{AccessibleStringProperty, WindowInner},
};
use tokio::runtime::Runtime;

use super::{
    Pump, StoryboardStore,
    find::{all_labelled, click, click_labelled, labelled, middle},
    music_card, music_cards, profile, review_window,
};
use crate::{
    AppWindow, BookParagraphData, BookReaderData, BooksData, DownloadsData, ExtensionsData,
    HomeData, HomeRail, LinkData, LinkDeviceRow, ListRow, ListSection, LiveTvData, MangaData,
    MangaReaderData, Motion, MusicData, MyListsData, NoticeAct, NoticeKind, OnboardingData,
    PageKind, Poster, ProfilesData, SeerrData, SeerrRequestRow, SettingsData, SettingsPanel,
    SignInData, SignInStep, StreamingData, TitleData,
    artwork_store::ArtworkStore,
    cards::Cards,
    focus::{self, Step},
    frames::Frames,
    keys::Pressed,
    navigation::Page,
    pages::{
        Command, Context, Controller, book_reader::set_book_appearance, books::BooksController,
        link::show_devices, live_tv::LiveTvController, manga::MangaController,
        my_lists::MyListsController, notice,
    },
    roam::Roam,
};

const FRAME: Duration = Duration::from_millis(16);
const SHEET_CONTROLS: usize = 14;

fn frames(pump: &Pump, count: usize) {
    for _ in 0..count {
        pump.clock.set(pump.clock.get() + FRAME);
        pump.step();
    }
}

fn press(ui: &AppWindow, key: Key) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

fn offline_context(ui: &AppWindow, runtime: &Runtime, root: &Path) -> Rc<Context> {
    let app = Arc::new(App::synthetic().unwrap());

    runtime.block_on(async {
        let profile = app.create_profile("Fixture".into(), None).await.unwrap();

        app.switch_profile(profile.id, None).await.unwrap();
    });

    let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();

    Context::new(
        ui,
        app,
        runtime.handle().clone(),
        Cards::new(artwork, Frames::open(root.join("frames"))),
        StoryboardStore::new(root.join("storyboards"), 0),
        None,
        true,
    )
}

fn enter_on_the_notice(pump: &Pump, ui: &AppWindow, controller: &dyn Controller) {
    let content = controller.focus().borrow().content();
    let spot = Target::item(content, focus::row(notice::ROW), focus::key(0));
    let enter = Pressed::plain(String::from(char::from(Key::Return)));

    controller.focus().borrow_mut().focus_on(spot);

    let step = controller.focus().borrow_mut().handle(ui, &enter);

    assert_eq!(step, Step::Handled);

    frames(pump, 3);
}

fn focused_label(ui: &AppWindow) -> Option<String> {
    let focused = WindowInner::from_pub(ui.window())
        .focus_item
        .borrow()
        .upgrade()?;
    let control = nearest_accessible_item(focused);

    control
        .accessible_string_property(AccessibleStringProperty::Label)
        .map(Into::into)
}

fn tabs_to(pump: &Pump, ui: &AppWindow, label: &str) -> bool {
    (0..SHEET_CONTROLS).any(|_| {
        press(ui, Key::Tab);
        frames(pump, 1);

        focused_label(ui).as_deref() == Some(label)
    })
}

fn play_music(pump: &Pump, ui: &AppWindow) {
    let data = ui.global::<MusicData>();
    let songs = ["First", "Second", "Third"].map(|title| music_card(title, "", 1));

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Music);
    data.set_queue(music_cards(&songs));
    data.set_current(songs[0].clone());
    data.set_visible(true);
    data.set_expanded(true);
    frames(pump, 90);
}

#[test]
fn manga_page_bar_stays_when_the_bottom_bar_is_hidden() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MangaReaderData>();
    let sought = Rc::new(Cell::new(-1));
    let target = sought.clone();

    data.on_seek(move |page| target.set(page));
    data.set_page_count(8);
    data.set_progress_bar(true);
    data.set_chrome(true);
    ui.set_page(PageKind::MangaReader);
    frames(&pump, 10);

    let above_the_bar = labelled(&ui, "Page 3");

    assert_eq!(above_the_bar.origin.y + above_the_bar.size.height, 852.0);

    data.set_chrome(false);
    frames(&pump, 10);

    let at_the_edge = labelled(&ui, "Page 3");

    assert_eq!(at_the_edge.origin.y + at_the_edge.size.height, 900.0);

    click(&pump, &ui, middle(at_the_edge));

    assert_eq!(sought.get(), 2);
    assert!(!data.get_chrome());
}

#[test]
fn first_book_page_stays_still_when_nothing_comes_before_it() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<BookReaderData>();
    let bullet = "•";

    ui.global::<Motion>().set_live(true);
    set_book_appearance(&data, BookSettings::default());
    data.set_scroll(false);
    data.set_blocks(ModelRc::new(VecModel::from(vec![BookParagraphData {
        text: "The harbour was quiet.".into(),
        kind: 3,
        ..Default::default()
    }])));
    data.set_at_start(true);
    ui.set_page(PageKind::BookReader);
    frames(&pump, 90);

    let resting = labelled(&ui, bullet).origin.x;

    data.set_direction(-1);
    data.set_turn_serial(1);
    frames(&pump, 3);

    assert_eq!(labelled(&ui, bullet).origin.x, resting);

    data.set_at_start(false);
    data.set_turn_serial(2);
    frames(&pump, 3);

    assert_ne!(labelled(&ui, bullet).origin.x, resting);
}

#[test]
fn closing_music_player_takes_no_clicks() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();

    data.on_control(move |_| count.set(count.get() + 1));
    play_music(&pump, &ui);

    let stop = middle(labelled(&ui, "Stop"));

    click(&pump, &ui, stop);

    assert_eq!(calls.get(), 1);

    data.set_expanded(false);
    frames(&pump, 1);
    click(&pump, &ui, stop);

    assert_eq!(calls.get(), 1);
}

#[test]
fn stopped_mini_player_cannot_open_the_full_player() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();

    play_music(&pump, &ui);
    data.set_expanded(false);
    frames(&pump, 60);

    let open = middle(labelled(&ui, "Open now playing"));

    data.set_visible(false);
    frames(&pump, 1);
    click(&pump, &ui, open);

    assert!(!data.get_expanded());
}

#[test]
fn closing_book_forms_take_no_clicks() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<BooksData>();
    let searches = Rc::new(Cell::new(0));
    let count = searches.clone();

    data.on_match_search(move |_| count.set(count.get() + 1));
    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Books);
    data.set_link_book(true);
    frames(&pump, 90);

    let search = middle(labelled(&ui, "Search AniList"));

    click(&pump, &ui, search);

    assert_eq!(searches.get(), 1);

    data.set_link_book(false);
    frames(&pump, 1);
    click(&pump, &ui, search);

    assert_eq!(searches.get(), 1);
}

#[test]
fn closing_source_filters_take_no_clicks() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<StreamingData>();
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    let providers = ["Every provider", "Sample Library", "Second Library"];

    data.on_additional_provider(move |_| count.set(count.get() + 1));
    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Title);
    ui.global::<TitleData>().set_source_drawer(true);
    data.set_available(true);
    data.set_tab(2);
    data.set_provider_index(1);
    data.set_providers(ModelRc::new(VecModel::from(
        providers.map(Into::into).to_vec(),
    )));
    data.set_search_across(true);
    frames(&pump, 90);

    let provider = all_labelled(&ui, providers[0])
        .into_iter()
        .find(|area| area.size.width == 48.0)
        .map(middle)
        .expect("each provider has a switch");

    click(&pump, &ui, provider);

    assert_eq!(changes.get(), 1);

    data.set_search_across(false);
    frames(&pump, 1);
    click(&pump, &ui, provider);

    assert_eq!(changes.get(), 1);
}

#[test]
fn music_player_forgets_its_focus_when_it_closes() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();

    play_music(&pump, &ui);
    data.set_player_focus(4);
    data.set_expanded(false);
    frames(&pump, 30);

    assert_eq!(data.get_player_focus(), -1);
}

#[test]
fn failed_refresh_is_named_above_requests_already_listed() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<SeerrData>();
    let notice = "Your requests couldn’t be loaded";

    ui.set_page(PageKind::Settings);
    ui.global::<SettingsData>()
        .set_panel(SettingsPanel::Requests);
    data.set_connected(true);
    data.set_requests(ModelRc::new(VecModel::from(vec![SeerrRequestRow {
        title: "The Long Night".into(),
        ..Default::default()
    }])));
    frames(&pump, 10);

    assert!(all_labelled(&ui, notice).is_empty());

    data.set_requests_failed(true);
    frames(&pump, 10);

    assert!(!all_labelled(&ui, notice).is_empty());
    assert!(!all_labelled(&ui, "The Long Night").is_empty());
}

const LONG_NOTICE: &str = "That folder could not be added: the folder /home/me/Videos/Collection/\
    Seasonal recordings from the living room/2026/Winter is on a disk that is not connected, or \
    the account that runs akaru may not read it. Connect the disk and try once more.";

fn notice_height(pump: &Pump, ui: &AppWindow) -> f32 {
    frames(pump, 20);
    labelled(ui, LONG_NOTICE).size.height
}

#[test]
fn long_sign_in_errors_are_shown_whole() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<SignInData>();

    data.set_backend("Jellyfin".into());
    data.set_step(SignInStep::Server);
    data.set_error(LONG_NOTICE.into());
    ui.set_page(PageKind::SignIn);

    assert!(notice_height(&pump, &ui) > 50.0);
}

#[test]
fn long_setup_errors_are_shown_whole() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<OnboardingData>();

    data.set_step(4);
    data.set_notice(LONG_NOTICE.into());
    ui.set_page(PageKind::Onboarding);

    assert!(notice_height(&pump, &ui) > 50.0);
}

#[test]
fn long_profile_errors_are_shown_whole() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<ProfilesData>();
    let locked = profile(0, "Jordan", 0, true, false);

    data.set_profiles(ModelRc::new(VecModel::from(vec![locked])));
    data.set_unlocking(0);
    data.set_notice(LONG_NOTICE.into());
    ui.set_page(PageKind::Profiles);

    assert!(notice_height(&pump, &ui) > 50.0);
}

#[test]
fn a_long_list_name_leaves_room_for_its_count() {
    let (pump, ui, _context) = review_window(1040, 760);
    let name =
        "Shows to finish before the next season starts and everything moves again ".repeat(3);
    let entries = vec![ListRow::default(); 7];

    let section = ListSection {
        name: name.as_str().into(),
        entries: ModelRc::new(VecModel::from(entries)),
        ..Default::default()
    };

    ui.set_page(PageKind::MyLists);
    ui.global::<MyListsData>()
        .set_sections(ModelRc::new(VecModel::from(vec![section])));
    frames(&pump, 10);

    let title = labelled(&ui, &name);
    let count = all_labelled(&ui, "7")
        .into_iter()
        .find(|count| title.min_y() < count.center().y && count.center().y < title.max_y())
        .expect("the heading shows how many entries it holds");

    assert!(
        title.max_x() <= count.min_x(),
        "{title:?} runs under {count:?}"
    );
}

#[test]
fn a_device_check_keeps_the_question_about_unpairing() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<LinkData>();
    let revoked = Rc::new(Cell::new(0));
    let phone = |detail: &str| {
        vec![LinkDeviceRow {
            name: "Phone".into(),
            detail: detail.into(),
            ..Default::default()
        }]
    };

    data.on_action({
        let revoked = revoked.clone();

        move |name, _| {
            if name == "revoke" {
                revoked.set(revoked.get() + 1);
            }
        }
    });
    show_devices(&data, phone("Offline"), false);
    data.set_open(true);
    frames(&pump, 10);

    click_labelled(&pump, &ui, "Unpair device");
    show_devices(&data, phone("Connected"), false);
    frames(&pump, 10);

    assert!(all_labelled(&ui, "Unpair it").is_empty());

    click_labelled(&pump, &ui, "Unpair device");
    show_devices(&data, phone("Offline"), true);
    frames(&pump, 10);
    click_labelled(&pump, &ui, "Unpair it");

    assert_eq!(revoked.get(), 1);
}

#[test]
fn open_list_editor_holds_the_keyboard_until_escape() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MyListsData>();
    let saved = Rc::new(Cell::new(0));

    data.on_save({
        let saved = saved.clone();

        move |_| saved.set(saved.get() + 1)
    });
    data.on_close_editor({
        let ui = ui.as_weak();

        move || ui.unwrap().global::<MyListsData>().set_editing(false)
    });
    Rc::new(Roam::default()).bind(&ui);
    ui.set_page(PageKind::MyLists);
    ui.invoke_reclaim_keys();
    frames(&pump, 10);
    data.set_editing(true);
    frames(&pump, 10);

    assert!(tabs_to(&pump, &ui, "Save changes"));

    press(&ui, Key::Return);

    assert_eq!(saved.get(), 1);

    press(&ui, Key::Escape);
    frames(&pump, 10);

    assert!(!data.get_editing());
}

#[test]
fn open_download_sheets_hold_the_keyboard_until_escape() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<DownloadsData>();

    data.on_toggle_settings({
        let ui = ui.as_weak();

        move || {
            ui.unwrap()
                .global::<DownloadsData>()
                .set_settings_open(false)
        }
    });
    data.on_close_rule_editor({
        let ui = ui.as_weak();

        move || {
            ui.unwrap()
                .global::<DownloadsData>()
                .set_editing_rule(false)
        }
    });
    Rc::new(Roam::default()).bind(&ui);
    ui.set_page(PageKind::Downloads);
    ui.invoke_reclaim_keys();
    frames(&pump, 10);
    data.set_settings_open(true);
    frames(&pump, 10);

    assert!(tabs_to(&pump, &ui, "Save settings"));

    press(&ui, Key::Escape);
    frames(&pump, 10);

    assert!(!data.get_settings_open());

    data.set_editing_rule(true);
    frames(&pump, 10);

    assert!(tabs_to(&pump, &ui, "Save rule"));

    press(&ui, Key::Escape);
    frames(&pump, 10);

    assert!(!data.get_editing_rule());
}

#[test]
fn lists_stay_still_behind_their_open_panels() {
    let (pump, ui, _context) = review_window(1040, 760);
    let data = ui.global::<MyListsData>();
    let beside = LogicalPosition::new(200.0, 700.0);

    let section = ListSection {
        name: "Watching".into(),
        entries: ModelRc::new(VecModel::from(vec![ListRow::default(); 60])),
        ..Default::default()
    };
    let wheel = || {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: beside,
            delta_x: 0.0,
            delta_y: -120.0,
        });
        frames(&pump, 10);
    };

    ui.set_page(PageKind::MyLists);
    data.set_sections(ModelRc::new(VecModel::from(vec![section])));
    frames(&pump, 10);
    wheel();

    let scrolled = data.get_scroll();

    assert!(scrolled < 0.0);

    data.set_filters_open(true);
    frames(&pump, 10);
    wheel();

    assert_eq!(data.get_scroll(), scrolled);

    data.set_filters_open(false);
    data.set_editing(true);
    frames(&pump, 10);
    wheel();

    assert_eq!(data.get_scroll(), scrolled);
}

#[test]
fn enter_on_clear_filters_clears_them() {
    let (pump, ui, _context) = review_window(1040, 760);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let context = offline_context(&ui, &runtime, directory.path());
    let data = ui.global::<MyListsData>();

    let controller = MyListsController::open(&context, &ui, MyListsTab::Anime).unwrap();
    let no_match = notice::note(
        NoticeKind::NoMatch,
        "No titles match these filters",
        "",
        "Clear filters",
        NoticeAct::Filters,
    );

    data.set_search("nothing is called this".into());
    notice::offer(controller.focus(), &ui, &no_match);
    enter_on_the_notice(&pump, &ui, &*controller);

    assert_eq!(data.get_search(), "");
}

#[test]
fn an_empty_manga_list_leads_to_manga() {
    let (pump, ui, _context) = review_window(1040, 760);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let context = offline_context(&ui, &runtime, directory.path());
    let commands = Rc::new(RefCell::new(Vec::new()));
    let sent = commands.clone();

    context.set_navigator(move |command| sent.borrow_mut().push(command));

    let controller = MyListsController::open(&context, &ui, MyListsTab::Manga).unwrap();

    enter_on_the_notice(&pump, &ui, &*controller);

    assert_eq!(*commands.borrow(), [Command::Open(Page::Manga)]);
}

#[test]
fn a_failed_book_source_is_named_on_its_own_page_until_a_retry() {
    let (_pump, ui, _context) = review_window(1040, 760);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let context = offline_context(&ui, &runtime, directory.path());
    let data = ui.global::<BooksData>();
    let failed = notice::failed("Books from your servers");

    let controller = BooksController::open(&context, &ui).unwrap();

    data.set_source_page(true);
    data.set_notice(notice::loading());
    controller.home_failed(failed.clone());

    assert_eq!(data.get_notice(), notice::loading());

    data.invoke_action("home".into(), 0);

    assert_eq!(data.get_notice(), failed);

    data.invoke_action("home".into(), 0);

    assert_eq!(data.get_notice(), failed);
}

#[test]
fn a_manga_notice_outlives_the_search_of_the_library_folders() {
    let (pump, ui, _context) = review_window(1040, 760);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let context = offline_context(&ui, &runtime, directory.path());
    let data = ui.global::<MangaData>();

    let controller = MangaController::open(&context, &ui, None).unwrap();

    assert_eq!(data.get_notice(), notice::offline());

    pump.run_for(Duration::from_millis(400));

    assert_eq!(data.get_notice(), notice::offline());

    controller.trending_is(notice::failed("Manga"));

    assert_eq!(data.get_notice(), notice::failed("Manga"));
}

#[test]
fn a_live_tv_failure_stays_when_the_tab_changes() {
    let (pump, ui, _context) = review_window(1040, 760);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let context = offline_context(&ui, &runtime, directory.path());
    let data = ui.global::<LiveTvData>();

    context.app.set_offline_mode(true).unwrap();

    let _controller = LiveTvController::open(&context, &ui, LiveTvTab::Guide);

    pump.run_for(Duration::from_millis(400));

    assert_eq!(data.get_notice(), notice::offline());

    data.invoke_select_tab(1);

    assert_eq!(data.get_notice(), notice::offline());
}

#[test]
fn a_failed_first_extension_says_why() {
    let (pump, ui, _context) = review_window(1040, 760);
    let data = ui.global::<ExtensionsData>();
    let reason = "This folder holds no extension";

    ui.set_page(PageKind::Extensions);
    data.set_tab(0);
    data.set_failed(true);
    data.set_message(reason.into());
    frames(&pump, 10);

    assert!(!all_labelled(&ui, reason).is_empty());
    assert!(all_labelled(&ui, "Try again").is_empty());

    data.set_tab(1);
    data.set_can_retry(true);
    frames(&pump, 10);

    assert!(all_labelled(&ui, reason).is_empty());
    assert!(!all_labelled(&ui, "Try again").is_empty());
}

#[test]
fn the_arrows_of_a_sheet_do_not_scroll_the_page_behind_it() {
    let (pump, ui, _context) = review_window(1040, 760);
    let home = ui.global::<HomeData>();
    let profiles = ui.global::<ProfilesData>();
    let roam = Rc::new(Roam::default());

    let rails: Vec<_> = (70..74)
        .map(|row| HomeRail {
            row,
            posters: ModelRc::new(VecModel::from(vec![Poster::default(); 8])),
            ..Default::default()
        })
        .collect();

    roam.bind(&ui);
    home.set_no_sources(false);
    home.set_rails(ModelRc::new(VecModel::from(rails)));
    ui.set_page(PageKind::Home);
    ui.invoke_reclaim_keys();
    frames(&pump, 10);
    profiles.set_editor_open(true);
    frames(&pump, 10);

    assert!(!roam.scroll(&ui, Direction::Down));

    profiles.set_editor_open(false);
    frames(&pump, 10);

    assert!(roam.scroll(&ui, Direction::Down));
}

#[test]
fn tab_shows_a_control_that_moves_down_while_the_page_travels() {
    let (pump, ui, _context) = review_window(1040, 760);
    let home = ui.global::<HomeData>();
    let roam = Rc::new(Roam::default());

    let posters = || ModelRc::new(VecModel::from(vec![Poster::default(); 8]));
    let filled = |row| HomeRail {
        row,
        posters: posters(),
        ..Default::default()
    };
    let empty = |row, failed| HomeRail {
        row,
        failed,
        empty: "Nothing here".into(),
        ..Default::default()
    };

    let rails = Rc::new(VecModel::from(vec![
        filled(70),
        filled(71),
        empty(72, false),
        empty(73, true),
    ]));

    roam.bind(&ui);
    home.set_no_sources(false);
    home.set_rails(rails.clone().into());
    ui.set_page(PageKind::Home);
    ui.invoke_reclaim_keys();
    frames(&pump, 40);
    ui.global::<Motion>().set_live(true);
    roam.walk(&ui, false);
    frames(&pump, 6);
    rails.set_row_data(2, filled(72));
    frames(&pump, 90);

    let button = labelled(&ui, "Try again");

    assert!(button.origin.y > 0.0, "{button:?}");
    assert!(button.origin.y + button.size.height < 760.0, "{button:?}");
}
