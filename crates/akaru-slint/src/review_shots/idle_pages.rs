use slint::{ComponentHandle, LogicalPosition, Model, ModelRc, VecModel, platform::WindowEvent};

use super::super::{
    Shots,
    browse::feature,
    lockers, music_art, pictured, profile, rail,
    reading_shots::reading_art,
    still, strings,
    title_page::{FORMS, choose_form},
    trackers, wide,
};
use crate::{
    AccountsData, ActionItem, BackdropSpotlightData, DownloadQueueRow, DownloadsData, Episode,
    EpisodeRow, HomeData, HoverCard, InboxFileRow, InboxGroupRow, InboxRootRow, InboxSuggestion,
    LibrariesData, LibraryData, LibraryTile, ListFilter, ListRow, ListSection, Look,
    MangaChapterRow, MangaImage, MangaReaderData, MangaShelf, MatchInboxData, MyListsData,
    NavState, NoticeData, NoticeRow, NovelSection, NovelsData, OnboardingData, PageKind,
    PlaybackFailure, Poster, ProfilesData, RewatchData, SavedDownloadCard, SettingsData,
    SignInData, SignInStep, Slide, SpotlightData, StatsData, StatsMetric, Styles, Tip, TitleData,
    TitleHeader, TitleMenu, TitlePersonRow,
};

const PICTURES: usize = 6;

pub(super) fn rows<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.into_iter().collect::<Vec<_>>()))
}

fn posters(count: usize) -> Vec<Poster> {
    (0..count)
        .map(|index| Poster {
            id: i32::try_from(index).unwrap(),
            title: format!("Title {index}").into(),
            format_line: "2024 - Anime".into(),
            cover: music_art(index % PICTURES, false),
            score: 82,
            score_text: "82%".into(),
            releasing: index % 4 == 0,
            next_episode: if index % 4 == 0 { "Ep 7 in 2d" } else { "" }.into(),
            progress: if index % 3 == 0 { 0.4 } else { 0.0 },
            progress_text: if index % 3 == 0 { "5/12" } else { "" }.into(),
            action: "Watch".into(),
            ..Default::default()
        })
        .collect()
}

fn episodes(count: i32) -> Vec<Episode> {
    (1..=count)
        .map(|number| wide(number, "Orbit of Ash", 1, number, "Low Orbit", 0.3))
        .collect()
}

fn slides(count: i32) -> ModelRc<Slide> {
    rows((0..count).map(|index| Slide {
        id: index,
        title: format!("Feature {index}").into(),
        genres: strings(&["Action", "Space"]),
        score: 88,
        score_text: "88%".into(),
        releasing: true,
        episodes: "12 episodes".into(),
        synopsis: "A crew charts a route through islands that only appear after dark.".into(),
        cover: music_art(usize::try_from(index).unwrap(), false),
        banner: lockers(),
        has_banner: true,
    }))
}

pub(super) fn show_featured(shots: &Shots) {
    let featured = shots.ui.global::<BackdropSpotlightData>();

    featured.set_item(slides(1).row_data(0).unwrap());
    featured.set_count(3);
}

pub(super) fn show_home(shots: &Shots) {
    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    shots.ui.set_rail_current(0);
    crate::pages::home::show_banner(&home, lockers());
    home.set_continue_watching(rows(episodes(8)));
    home.set_rails(rows([
        rail(1, 1, "Continue watching", episodes(8)),
        rail(1, 2, "Next up", episodes(8)),
    ]));
    home.set_aired(rows(episodes(6)));
}

pub(super) fn home(shots: &Shots) {
    let home = shots.ui.global::<HomeData>();

    show_home(shots);
    shots.take("home");

    home.set_panel(1);
    shots.take("home-panel");
    home.set_panel(0);

    home.set_no_sources(true);
    home.set_rails(ModelRc::default());
    home.set_continue_watching(ModelRc::default());
    home.set_aired(ModelRc::default());
    shots.take("home-empty");
}

pub(super) fn styles(shots: &Shots) {
    let home = shots.ui.global::<HomeData>();

    show_home(shots);
    feature(&shots.ui, &slides(1).iter().collect::<Vec<_>>(), 0);
    for style in crate::styles::STYLES {
        crate::styles::apply(&shots.ui, style);
        shots.take(style.key);
    }

    home.set_actions_open(true);
    shots.take("style-menu");
    home.set_actions_open(false);

    home.set_panel(shots.ui.global::<Styles>().get_panel());
    shots.take("style-picker");
}

pub(super) fn libraries(shots: &Shots) {
    let data = shots.ui.global::<LibrariesData>();

    shots.ui.set_page(PageKind::Libraries);
    shots.ui.set_rail_current(1);
    data.set_heading("Libraries".into());
    data.set_banner(lockers());
    data.set_tiles(rows((0..8).map(|index| LibraryTile {
        key: index,
        name: format!("Library {index}").into(),
        detail: "120 titles".into(),
        source: "Living Room".into(),
        artwork: still(u8::try_from(index * 30).unwrap()),
        ..Default::default()
    })));
    shots.take("libraries");
}

pub(super) fn show_library(shots: &Shots) {
    let data = shots.ui.global::<LibraryData>();

    shots.ui.set_page(PageKind::Library);
    shots.ui.set_rail_current(1);
    data.set_name("All titles".into());
    data.set_count("60 titles".into());
    data.set_searchable(true);
    data.set_sorts(strings(&["Library order", "Title", "Newest", "Score"]));
    data.set_banner(lockers());
    data.set_continue_watching(rail(1, 0, "Continue watching", episodes(6)));
    data.set_posters(rows(posters(60)));
}

pub(super) fn library(shots: &Shots) {
    show_library(shots);
    shots.take("library");

    shots.ui.global::<LibraryData>().set_scroll(-900.0);
    shots.take("library-scrolled");
}

fn scroll(shots: &Shots, distance: f32) {
    shots
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(20.0, shots.size.height as f32 * 0.7),
            delta_x: 0.0,
            delta_y: distance,
        });
}

pub(super) fn show_discover(shots: &Shots) {
    shots.ui.set_page(PageKind::Discover);
    shots.ui.set_rail_current(6);
    shots.ui.set_slides(slides(3));
    shots.ui.set_genres(strings(&["All", "Action", "Drama"]));
    shots.ui.set_trending(rows(posters(20)));
    shots.ui.set_aired(rows(episodes(8)));
}

pub(super) fn discover(shots: &Shots) {
    show_discover(shots);
    shots.take("discover-anime");

    scroll(shots, -4000.0);
    shots.take("discover-scrolled-away");
    scroll(shots, 4000.0);

    shots.ui.set_tab(1);
    shots.take("discover-schedule");

    shots.ui.set_tab(2);
    shots.take("discover-manga");
}

pub(super) fn show_title(shots: &Shots) {
    let title = shots.ui.global::<TitleData>();

    shots.ui.set_page(PageKind::Title);
    title.set_header(TitleHeader {
        id: 11,
        title: "Orbit of Ash".into(),
        kind: "show".into(),
        format_line: "2024 - Anime".into(),
        synopsis: "A crew charts a route through islands that only appear after dark.".into(),
        cover: music_art(0, false),
        banner: lockers(),
        banner_url: "banner".into(),
        genres: strings(&["Action", "Space"]),
        seasons: strings(&["Season 1", "Season 2", "Season 3"]),
        playable: true,
        in_library: true,
        play_label: "Play".into(),
        ..Default::default()
    });
    title.set_actions(rows([(2, "Mark watched"), (3, "Add to list")].map(
        |(key, label)| ActionItem {
            key,
            label: label.into(),
            enabled: true,
            ..Default::default()
        },
    )));
    title.set_up_next(rows(episodes(6)));
    title.set_episodes(rows((1..=12).map(|number| EpisodeRow {
        key: number,
        number,
        title: format!("Episode {number}").into(),
        summary: "The windows hold the last of the day.".into(),
        thumbnail: still(u8::try_from(number * 20).unwrap()),
        length: "24m".into(),
        watched: number < 4,
        progress: if number == 4 { 0.4 } else { 0.0 },
        playable: true,
        ..Default::default()
    })));
    title.set_characters(rows((0..6).map(|index| TitlePersonRow {
        name: format!("Person {index}").into(),
        detail: "Main".into(),
        portrait: reading_art(u8::try_from(index * 40).unwrap()),
        ..Default::default()
    })));
}

pub(super) fn title(shots: &Shots) {
    let title = shots.ui.global::<TitleData>();
    let styled = shots.ui.global::<Look>().get_title_form();
    let show = |name: &str| {
        shots.take(name);
        title.set_scroll(-700.0);
        shots.take(&format!("{name}-scrolled"));
        title.set_scroll(0.0);
    };

    show_title(shots);
    show("title");
    for form in FORMS {
        choose_form(&shots.ui, form);
        show(&format!("title-{form:?}"));
    }
    choose_form(&shots.ui, styled);

    title.set_source_drawer(true);
    shots.take("title-sources");
    super::super::review_streaming_title(shots);
    title.set_source_drawer(false);

    title.set_episode_info(title.get_episodes().row_data(0).unwrap());
    title.set_episode_info_open(true);
    shots.take("title-episode-info");
    title.set_episode_info_open(false);
    shots.take("title-closed");
}

pub(super) fn sign_in(shots: &Shots) {
    let data = shots.ui.global::<SignInData>();

    shots.ui.set_page(PageKind::SignIn);

    for (step, name) in [
        (SignInStep::Choose, "sign-in-choose"),
        (SignInStep::Server, "sign-in-server"),
        (SignInStep::Connected, "sign-in-connected"),
    ] {
        data.set_step(step);
        shots.take(name);
    }

    data.set_code("482913".into());
    data.set_status("Waiting for you to enter the code…".into());
    data.set_step(SignInStep::QuickConnect);
    shots.take("sign-in-waiting");

    data.set_code("".into());
    shots.take("sign-in-code-gone");
}

pub(super) fn settings_server_sign_in(shots: &Shots) {
    shots.ui.set_page(PageKind::SettingsServerSignIn);
    shots.ui.global::<SignInData>().set_step(SignInStep::Server);
    shots.take("settings-server-sign-in");
}

pub(super) fn match_inbox(shots: &Shots) {
    let data = shots.ui.global::<MatchInboxData>();
    let files = |folder: i32| {
        rows((0..4).map(move |index| InboxFileRow {
            name: format!("Northern Signal {folder} {index}.mkv").into(),
            detail: "1.1 GB".into(),
            selected: index == 0,
            suggestions: rows([InboxSuggestion {
                name: "Northern Signal".into(),
                id: "1".into(),
                reason: "Same name".into(),
            }]),
        }))
    };

    shots.ui.set_page(PageKind::MatchInbox);
    shots.ui.set_rail_current(23);
    data.set_tabs(strings(&["To review", "Scans", "Ignored", "Hidden"]));
    data.set_groups(rows((0..5).map(|index| InboxGroupRow {
        folder: format!("Folder {index}").into(),
        path: "/media/anime".into(),
        active: index == 0,
        files: files(index),
    })));
    data.set_roots(rows([InboxRootRow {
        path: "/media/anime".into(),
        status: "Watching".into(),
    }]));
    shots.take("match-inbox");

    data.set_manage_roots(true);
    shots.take("match-inbox-folders");
}

pub(super) fn accounts(shots: &Shots) {
    let data = shots.ui.global::<AccountsData>();

    shots.ui.set_page(PageKind::Accounts);
    data.set_account_state("Local lists on this device".into());
    data.set_trackers(trackers());

    data.set_flow(2);
    shots.take("accounts-token");

    data.set_flow(1);
    shots.take("accounts-waiting");

    data.set_flow(0);
    shots.take("accounts");
}

pub(super) fn show_downloads(shots: &Shots) {
    let data = shots.ui.global::<DownloadsData>();

    shots.ui.set_page(PageKind::Downloads);
    shots.ui.set_rail_current(21);
    data.set_queue(rows((0..6).map(|index| DownloadQueueRow {
        key: index.to_string().into(),
        title: format!("Episode {index}").into(),
        subtitle: "Living Room".into(),
        status: "Downloading".into(),
        progress: 0.4,
        running: true,
        ..Default::default()
    })));
    data.set_saved(rows((0..6).map(|index| SavedDownloadCard {
        key: index.to_string().into(),
        title: format!("Title {index}").into(),
        detail: "2 items offline".into(),
        size: "4.8 GB".into(),
        cover: still(120),
    })));
}

pub(super) fn show_my_lists(shots: &Shots) {
    let data = shots.ui.global::<MyListsData>();

    shots.ui.set_page(PageKind::MyLists);
    shots.ui.set_rail_current(5);
    data.set_source("AniList".into());
    data.set_groups(strings(&["All lists", "In progress", "Planned"]));
    data.set_filters(rows((0..7).map(|_| ListFilter {
        options: strings(&["All", "One"]),
        selection: 0,
    })));
    data.set_sections(rows([ListSection {
        name: "In progress".into(),
        entries: rows((0..60).map(|index| ListRow {
            index,
            name: format!("Title {index}").into(),
            caption: "Spring 2021".into(),
            cover: music_art(usize::try_from(index).unwrap() % PICTURES, false),
            detail: "7/12".into(),
            show_progress: index % 3 == 0,
            progress: 0.5,
            ..Default::default()
        })),
        ..Default::default()
    }]));
}

pub(super) fn my_lists(shots: &Shots) {
    let data = shots.ui.global::<MyListsData>();

    show_my_lists(shots);
    shots.take("my-lists");

    data.set_editor_x(500.0);
    data.set_editor_y(400.0);
    data.set_menu_open(true);
    shots.take("my-lists-menu");
    data.set_menu_open(false);
    shots.take("my-lists-menu-closed");
}

pub(super) fn stats(shots: &Shots) {
    let data = shots.ui.global::<StatsData>();

    shots.ui.set_page(PageKind::Stats);
    shots.ui.set_rail_current(35);
    data.set_metrics(rows((0..8).map(|index| StatsMetric {
        name: format!("Metric {index}").into(),
        count: "172".into(),
        detail: "Episodes completed".into(),
        magnitude: 172.0,
        unit: "".into(),
    })));
    shots.take("stats");
}

pub(super) fn profiles(shots: &Shots) {
    let data = shots.ui.global::<ProfilesData>();

    show_profiles(shots);
    shots.ui.set_page(PageKind::Profiles);
    shots.take("profiles");

    data.set_unlocking(1);
    shots.take("profiles-pin");
    data.set_unlocking(-1);
}

fn show_profiles(shots: &Shots) {
    let data = shots.ui.global::<ProfilesData>();
    let everyone = [
        pictured(0, "Jordan", true),
        profile(1, "Sam", 2, true, false),
        profile(2, "Kids", 4, false, false),
    ];

    data.set_current(everyone[0].clone());
    data.set_profiles(rows(everyone));
    data.set_can_delete(true);
}

pub(super) fn onboarding(shots: &Shots) {
    let data = shots.ui.global::<OnboardingData>();

    data.set_profile(profile(0, "Jordan", 0, false, true));
    data.set_name("Jordan".into());
    shots.ui.set_page(PageKind::Onboarding);

    for step in 0..6 {
        data.set_step(step);
        shots.take(&format!("onboarding-{step}"));
    }

    data.set_step(3);
    data.set_anilist(1);
    shots.take("onboarding-waiting");
    data.set_anilist(0);
}

pub(super) fn manga_title(shots: &Shots) {
    super::super::reading_shots::manga_entry(shots, "The Star Cartographer", reading_art(90));
    shots.take("manga-title");
}

pub(super) fn manga_reader(shots: &Shots) {
    let data = shots.ui.global::<MangaReaderData>();
    let pages = (0..6).map(|page| MangaImage {
        artwork: reading_art(page * 40),
        loaded: page < 4,
        width_ratio: 2.0 / 3.0,
        strip_offset: f32::from(page) * 1.5,
        strip_height: 1.5,
        ..Default::default()
    });

    shots.ui.set_page(PageKind::MangaReader);
    data.set_zoom(1.0);
    data.set_title("The Star Cartographer".into());
    data.set_chapter("Chapter 8".into());
    data.set_page_count(6);
    data.set_strip_length(9.0);
    data.set_spread(rows(pages.clone().take(1)));
    data.set_pages(rows(pages));

    for (chrome, name) in [(true, "manga-reader"), (false, "manga-reader-bare")] {
        data.set_chrome(chrome);
        shots.take(name);
    }
}

pub(super) fn novels(shots: &Shots) {
    let data = shots.ui.global::<NovelsData>();

    shots.ui.set_page(PageKind::Novels);
    shots.ui.set_rail_current(10);
    data.set_shelves(rows([MangaShelf {
        title: "Popular".into(),
        entries: rows(posters(12)),
    }]));
    shots.take("novels");

    data.set_entry(true);
    data.set_title("The Star Cartographer".into());
    data.set_description("An apprentice mapmaker charts a route.".into());
    data.set_cover(reading_art(90));
    data.set_banner(lockers());
    data.set_categories(rows((0..6).map(|index| NovelSection {
        index,
        title: format!("Volume {index}").into(),
        cover: reading_art(u8::try_from(index * 30).unwrap()),
        total: 20,
        read: index * 3,
        started: index > 0,
    })));
    data.set_chapters(rows((0..20).map(|index| MangaChapterRow {
        index,
        name: format!("Chapter {index}").into(),
        number: index.to_string().into(),
        ..Default::default()
    })));
    data.set_pages(1);
    data.set_total(20);
    shots.take("novels-entry");

    data.set_picker_open(true);
    shots.take("novels-picker");
    data.set_picker_open(false);
    shots.take("novels-picker-closed");
}

pub(super) fn books(shots: &Shots) {
    shots.ui.set_page(PageKind::Books);
    shots.take("books");
}

pub(super) fn show_spotlight(shots: &Shots) {
    let data = shots.ui.global::<SpotlightData>();

    data.set_query("orbit".into());
    data.set_open(true);
}

pub(super) fn show_notices(shots: &Shots) -> ModelRc<NoticeRow> {
    let notices = rows((1..=4).map(|id| NoticeRow {
        id,
        heading: "New episode".into(),
        detail: "Orbit of Ash, episode 4".into(),
        unread: id < 3,
        ..Default::default()
    }));
    let data = shots.ui.global::<NoticeData>();

    data.set_unread(2);
    data.set_history(notices.clone());

    notices
}

pub(super) fn pop_outs(shots: &Shots) {
    let ui = &shots.ui;
    let profiles = ui.global::<ProfilesData>();
    let notices = ui.global::<NoticeData>();
    let hover = ui.global::<HoverCard>();
    let tip = ui.global::<Tip>();

    show_home(shots);
    show_profiles(shots);

    ui.global::<NavState>().set_more_open(true);
    shots.take("more-menu");
    ui.global::<NavState>().set_more_open(false);
    shots.take("more-menu-closed");

    profiles.set_menu_open(true);
    shots.take("profile-menu");
    profiles.set_menu_open(false);
    shots.take("profile-menu-closed");

    profiles.set_editor_name("Jordan".into());
    profiles.set_editor_open(true);
    shots.take("profile-editor");
    profiles.set_confirm_delete(true);
    shots.take("profile-editor-delete");
    profiles.set_confirm_delete(false);
    profiles.set_editor_open(false);
    shots.take("profile-editor-closed");

    let rows = show_notices(shots);

    notices.set_toasts(rows);
    shots.take("toasts");
    notices.set_toasts(ModelRc::default());
    notices.set_open(true);
    shots.take("notices");
    notices.set_open(false);
    shots.take("notices-closed");

    hover.invoke_show(posters(1).remove(0), 140.0, 330.0, 226.0, 410.0);
    shots.take("hover-card");
    hover.set_open(false);
    shots.take("hover-card-closed");

    tip.set_text("Settings".into());
    tip.set_x(500.0);
    tip.set_y(80.0);
    tip.set_open(true);
    shots.take("tip");
    tip.set_open(false);

    show_spotlight(shots);
    shots.take("spotlight");
    ui.global::<SpotlightData>().set_open(false);
    ui.invoke_reclaim_keys();
    shots.take("spotlight-closed");

    ui.global::<TitleMenu>().set_x(400.0);
    ui.global::<TitleMenu>().set_y(300.0);
    ui.global::<TitleMenu>().set_open(true);
    shots.take("title-menu");
    ui.global::<TitleMenu>().set_open(false);

    ui.global::<PlaybackFailure>()
        .set_reason("The file could not be opened.".into());
    ui.global::<PlaybackFailure>().set_visible(true);
    shots.take("playback-failure");
    ui.global::<PlaybackFailure>().set_visible(false);

    ui.global::<RewatchData>().set_label("Orbit of Ash".into());
    ui.global::<RewatchData>().set_ticket(1);
    shots.take("rewatch");
    ui.global::<RewatchData>().set_ticket(0);

    ui.global::<SettingsData>()
        .set_license("Sample licence".into());
    shots.take("licence");
    ui.global::<SettingsData>().set_license("".into());

    ui.set_route_loading(true);
    shots.take("route-loading");
    ui.set_route_loading(false);
    shots.take("all-closed");
}
