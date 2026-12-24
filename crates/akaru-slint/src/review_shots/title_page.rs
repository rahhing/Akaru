use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    ops::Range,
    rc::Rc,
    time::Duration,
};

use akaru_app::ProfileSettings;
use slint::{
    ComponentHandle, Image, LogicalPosition, Model, ModelRc, PhysicalSize, Rgba8Pixel,
    SharedPixelBuffer, VecModel,
    platform::{PointerEventButton, WindowEvent},
    private_unstable_api::re_exports::SlintContext,
};

use super::{
    Pump, Shots,
    find::{all_labelled, all_starting_with, click_labelled, labelled},
    motion::motion_shots,
    music_art, review_window,
    source_browser::set_releases,
    still, strings,
};
use crate::{
    AppWindow, EpisodeForm, EpisodeRow, Feature, FocusState, Form, HomeRail, Ids, Look, MangaData,
    Motion, NovelsData, PageKind, Poster, ReadingStory, SeasonPill, ShellLayout, ShownTitle, Slide,
    StreamingData, TitleData, TitleForm, TitleForms, TitleHeader, WatchOrderData, appearance,
    styles, text,
};

pub(super) const FORMS: [TitleForm; 3] = [TitleForm::Refined, TitleForm::Cinema, TitleForm::Type];

pub(super) fn choose_form(ui: &AppWindow, form: TitleForm) {
    if !ui.global::<Form>().get_phone() {
        ui.global::<Look>().set_title_form(form);
    }
}

const EPISODES: i32 = 240;

fn white_banner() -> Image {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(960, 540);

    pixels
        .make_mut_slice()
        .fill(Rgba8Pixel::new(255, 255, 255, 255));

    Image::from_rgba8(pixels)
}

pub(super) fn show_series(ui: &AppWindow, banner: Image) {
    let data = ui.global::<TitleData>();
    let pill = |label: &str, art| SeasonPill {
        label: label.into(),
        detail: "120 episodes".into(),
        cover: music_art(art, false),
        has_metadata: true,
        ..Default::default()
    };
    let episodes = (1..=EPISODES)
        .map(|number| EpisodeRow {
            key: number,
            number,
            label: format!("Episode {number}").into(),
            title: "Outer reef".into(),
            summary: "Fog settles around the lighthouse.".into(),
            length: "24m".into(),
            thumbnail: if number % 2 == 0 {
                music_art(2, false)
            } else {
                still(132)
            },
            watched: number < 4,
            playable: true,
            ..Default::default()
        })
        .collect::<Vec<_>>();

    ui.set_page(PageKind::Title);
    data.set_header(TitleHeader {
        id: 700,
        title: "Northern Wind".into(),
        kind: "Show".into(),
        format_line: "2022 · Show".into(),
        progress_text: "3".into(),
        total_text: "240".into(),
        play_label: "Resume S1 E4".into(),
        synopsis: "A coastal expedition charts the islands beyond the northern ridge. "
            .repeat(8)
            .into(),
        cover: music_art(1, false),
        banner,
        banner_url: "fixture:banner".into(),
        playable: true,
        seasons: strings(&["Season 1", "Season 2"]),
        season_items: ModelRc::new(VecModel::from(vec![
            pill("Season 1", 0),
            pill("Season 2", 2),
        ])),
        ..Default::default()
    });
    data.set_episodes(ModelRc::new(VecModel::from(episodes)));
    data.set_current_key(4);
    data.set_source_name("Plex · Home server".into());
}

fn show_readings(ui: &AppWindow) {
    let shown = ui.global::<TitleData>().get_header();
    let manga = ui.global::<MangaData>();
    let novel = ui.global::<NovelsData>();

    let facts = text::facts([shown.format_line.into(), "240 episodes".into()]);

    manga.set_title_page(true);
    manga.set_title(shown.title.clone());
    manga.set_facts(facts.clone());
    manga.set_description(shown.synopsis.clone());
    manga.set_cover(shown.cover.clone());
    manga.set_banner(shown.banner.clone());

    novel.set_entry(true);
    novel.set_title(shown.title);
    novel.set_facts(facts);
    novel.set_description(shown.synopsis);
    novel.set_cover(shown.cover);
    novel.set_banner(shown.banner);
}

#[test]
fn a_manga_and_a_novel_open_like_a_title_in_every_form() {
    for (width, height) in [(1024, 640), (1440, 900), (2000, 1125)] {
        let (pump, ui, _context) = review_window(width, height);

        ui.global::<ShellLayout>().set_reduced_motion(true);
        show_series(&ui, still(120));
        show_readings(&ui);

        let shown = ui.global::<TitleData>().get_header();

        for form in FORMS {
            choose_form(&ui, form);

            let [title, manga, novel] = [PageKind::Title, PageKind::MangaTitle, PageKind::Novels]
                .map(|page| {
                    ui.set_page(page);
                    for _ in 0..4 {
                        pump.step();
                    }

                    [
                        shown.title.as_str(),
                        shown.format_line.as_str(),
                        shown.synopsis.as_str(),
                        "More",
                    ]
                    .map(|label| all_labelled(&ui, label))
                });

            assert!(title.iter().all(|places| !places.is_empty()));
            assert_eq!(manga, title, "a manga in {form:?} at {width}x{height}");
            assert_eq!(novel, title, "a novel in {form:?} at {width}x{height}");
        }
    }
}

#[test]
fn the_whole_story_of_a_manga_opens_and_closes() {
    let (pump, ui, _context) = review_window(2000, 1125);
    let story = ui.global::<ReadingStory>();
    let measured = Rc::new(Cell::new(0));

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, still(120));
    show_readings(&ui);
    choose_form(&ui, TitleForm::Refined);
    story.on_measured({
        let measured = measured.clone();

        move || measured.set(measured.get() + 1)
    });
    ui.set_page(PageKind::MangaTitle);
    pump.step();
    pump.step();

    let folded = labelled(&ui, "Chapters").origin.y;
    let offers = all_labelled(&ui, "More").len();

    assert!(story.get_lengthy());

    click_labelled(&pump, &ui, "More");
    pump.step();

    assert!(story.get_expanded());
    assert!(labelled(&ui, "Chapters").origin.y > folded);

    click_labelled(&pump, &ui, "Less");
    pump.step();

    assert_eq!(labelled(&ui, "Chapters").origin.y, folded);

    ui.global::<MangaData>()
        .set_description("A short story.".into());
    pump.step();
    pump.step();

    assert!(!story.get_lengthy());
    assert_eq!(measured.get(), 1);
    assert!(all_labelled(&ui, "More").len() < offers);
}

#[test]
fn a_title_as_wide_as_the_window_leaves_no_bright_strip_beside_it() {
    let (pump, ui, _context) = review_window(1024, 640);
    let data = ui.global::<TitleData>();

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, white_banner());
    data.set_header(TitleHeader {
        title: "An Incomplete and Occasionally Truthful History of the Lighthouse Keepers' Dinner"
            .into(),
        ..data.get_header()
    });
    choose_form(&ui, TitleForm::Type);
    pump.run_for(Duration::from_millis(600));

    let pixels = pump.pixels.borrow();
    let line = &pixels[190 * 1024..][..1024];
    let beside = line[992].r;
    let edge = line[1020].r;

    assert!(
        edge < beside + 24,
        "{beside} beside the title, {edge} at the edge"
    );
}

#[test]
fn text_stays_readable_on_a_white_backdrop_in_every_form() {
    let (pump, ui, _context) = review_window(1440, 900);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, white_banner());

    let page_top = ui.global::<ShellLayout>().get_page_top() as usize;

    for (form, columns, top) in [
        (TitleForm::Refined, 700..970, page_top + 38),
        (TitleForm::Cinema, 500..720, 262),
        (TitleForm::Type, 750..830, page_top + 60),
    ] {
        choose_form(&ui, form);
        pump.run_for(Duration::from_millis(600));

        let pixels = pump.pixels.borrow();
        let brightest_unlettered = columns
            .flat_map(|x| (top..top + 30).map(move |y| (x, y)))
            .map(|(x, y)| pixels[y * 1440 + x].r)
            .max()
            .unwrap();
        let open_picture = pixels[260 * 1440 + 1400].r;

        assert!(
            brightest_unlettered < 90,
            "{form:?}: {brightest_unlettered}"
        );
        assert!(open_picture > 140, "{form:?}: {open_picture}");
    }
}

fn wear(pump: &Pump, ui: &AppWindow, style: &str) {
    let mut settings = ProfileSettings::default();

    settings.appearance.style = style.into();
    appearance::apply(ui, &settings, &[]);
    settle(pump);
}

fn assert_undimmed(pump: &Pump, ui: &AppWindow, style: &str, text: &str) {
    let name = labelled(ui, text);
    let pixels = pump.pixels.borrow();

    let left = name.origin.x.max(0.0) as usize;
    let brightest = |line: usize| {
        pixels[line * pump.width + left..][..name.size.width as usize]
            .iter()
            .map(|pixel| pixel.g)
            .max()
            .unwrap_or_default()
    };
    let lettered = (name.origin.y as usize..name.max_y() as usize)
        .map(brightest)
        .filter(|shade| *shade > 120)
        .collect::<Vec<_>>();
    let full = lettered.iter().filter(|shade| **shade >= 245).count();

    assert!(!lettered.is_empty(), "{style}: no letters");
    assert!(
        full * 10 >= lettered.len() * 9,
        "{style}: {full} of {} lines are white",
        lettered.len()
    );
}

#[test]
fn no_navigation_darkens_the_name_of_a_title() {
    let (pump, ui, _context) = review_window(2000, 1125);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, still(120));
    styles::offer(&ui);

    for style in styles::STYLES {
        wear(&pump, &ui, style.key);
        assert_undimmed(&pump, &ui, style.key, "Northern Wind");
    }
}

fn light_beside(pump: &Pump, ui: &AppWindow, text: &str) -> (u8, u8) {
    let name = all_starting_with(ui, text)
        .into_iter()
        .next()
        .unwrap_or_else(|| labelled(ui, &format!("4. {text}")));
    let pixels = pump.pixels.borrow();

    let (left, middle) = (name.origin.x as usize, name.center().y as usize);
    let light = |column: usize| {
        (middle - 3..=middle + 3)
            .map(|line| pixels[line * pump.width + column].g)
            .max()
            .unwrap_or_default()
    };

    let right = (left..name.max_x() as usize)
        .rfind(|column| light(*column) > 220)
        .expect("letters");
    let ground = light(right + 40);

    (
        light(left - 3).saturating_sub(ground),
        light(right + 4).saturating_sub(ground),
    )
}

#[test]
fn the_name_of_the_chosen_episode_glows_on_both_sides() {
    let (pump, ui, _context) = review_window(2000, 1125);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, still(120));
    styles::offer(&ui);

    let episodes = ui.global::<TitleData>().get_episodes();
    let mut chosen = episodes.row_data(3).expect("a fourth episode");

    chosen.title = "Lantern Hour".into();
    episodes.set_row_data(3, chosen);

    for style in styles::STYLES {
        wear(&pump, &ui, style.key);

        let (before, after) = light_beside(&pump, &ui, "Lantern Hour");

        assert!(
            after > 12 && before * 2 > after,
            "{}: {before} before the name, {after} after it",
            style.key
        );
    }
}

#[test]
fn no_navigation_darkens_the_name_of_a_novel_opened_from_its_page() {
    let (pump, ui, _context) = review_window(2000, 1125);
    let data = ui.global::<NovelsData>();

    ui.global::<ShellLayout>().set_reduced_motion(true);
    styles::offer(&ui);
    data.set_feature(Feature {
        item: Slide {
            title: "Paper Wings".into(),
            banner: still(120),
            ..Default::default()
        },
        reading: true,
        count: 1,
        banner: still(120),
        ..Default::default()
    });
    data.set_shelves(ModelRc::new(VecModel::from(vec![HomeRail {
        row: 1,
        title: "Trending".into(),
        posters: ModelRc::new(VecModel::from(vec![Poster::default()])),
        ..Default::default()
    }])));
    data.set_title("Northern Wind".into());
    ui.set_page(PageKind::Novels);

    for style in styles::STYLES {
        data.set_entry(false);
        wear(&pump, &ui, style.key);
        data.set_entry(true);
        settle(&pump);

        assert_undimmed(&pump, &ui, style.key, "Northern Wind");
    }
}

#[derive(Debug, Default)]
struct Reached {
    commands: BTreeSet<&'static str>,
    episodes: BTreeSet<i32>,
    seasons: BTreeSet<i32>,
    tabs: BTreeSet<i32>,
}

fn record_commands(ui: &AppWindow) -> Rc<RefCell<Reached>> {
    let reached = Rc::new(RefCell::new(Reached::default()));
    let data = ui.global::<TitleData>();
    let command = |name: &'static str| {
        let reached = reached.clone();

        move || {
            reached.borrow_mut().commands.insert(name);
        }
    };

    data.on_play(command("play"));
    data.on_toggle_saved(command("save"));

    let act = command("download");

    data.on_act(move |_| act());

    let source = command("source");
    let copies = command("play from");

    data.on_play_from(move |key| if key < 0 { source() } else { copies() });

    let download = command("download episode");

    data.on_download_episode(move |_| download());

    let seen = reached.clone();

    data.on_play_episode(move |key| {
        seen.borrow_mut().episodes.insert(key);
    });

    let seen = reached.clone();

    data.on_select_season(move |index| {
        seen.borrow_mut().seasons.insert(index);
    });

    let seen = reached.clone();

    data.on_select_tab(move |tab| {
        seen.borrow_mut().tabs.insert(tab);
    });

    reached
}

fn click_everywhere(pump: &Pump, ui: &AppWindow, width: u32, height: u32) {
    let top = ui.global::<ShellLayout>().get_page_top() as u32;

    click_between(pump, ui, width, top..height);
}

fn click_between(pump: &Pump, ui: &AppWindow, width: u32, lines: Range<u32>) {
    let data = ui.global::<TitleData>();

    for y in lines.step_by(29) {
        for x in (30..width - 20).step_by(32) {
            let position = LogicalPosition::new(x as f32, y as f32);

            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed {
                    position,
                    button: PointerEventButton::Left,
                },
                WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                },
            ] {
                ui.window().dispatch_event(event);
            }

            let changed = data.get_tab() != 0
                || data.get_season() != 0
                || data.get_expanded()
                || data.get_episode_info_open();

            if changed {
                data.set_tab(0);
                data.set_season(0);
                data.set_expanded(false);
                data.set_episode_info_open(false);
                pump.step();
            }
        }
        pump.step();
    }
}

fn every_form_reaches_everything(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);
    let data = ui.global::<TitleData>();
    let focus = ui.global::<FocusState>();
    let ids = ui.global::<Ids>();

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, still(120));
    data.set_can_download(true);
    data.set_tab(0);

    let episodes = data
        .get_episodes()
        .iter()
        .map(|row| EpisodeRow {
            sources: strings(&["Home server"]),
            ..row
        })
        .collect::<Vec<_>>();

    data.set_episodes(ModelRc::new(VecModel::from(episodes)));

    let reached = record_commands(&ui);

    let drawings = FORMS
        .map(|form| (form, EpisodeForm::Columns))
        .into_iter()
        .chain([(TitleForm::Refined, EpisodeForm::Table)]);

    for (form, rows) in drawings {
        *reached.borrow_mut() = Reached::default();
        choose_form(&ui, form);
        ui.global::<Look>().set_episodes(rows);
        data.set_scroll(0.0);
        pump.run_for(Duration::from_millis(300));
        click_everywhere(&pump, &ui, width, height);
        data.set_scroll(-(height as f32) * 0.45);
        pump.step();
        click_everywhere(&pump, &ui, width, height);

        {
            let reached = reached.borrow();
            let expected = [
                "download",
                "download episode",
                "play",
                "play from",
                "save",
                "source",
            ];

            assert_eq!(
                reached.commands.iter().copied().collect::<Vec<_>>(),
                expected,
                "{form:?} {rows:?}"
            );
            assert!(
                reached.episodes.len() >= 3,
                "{form:?} {rows:?}: {reached:?}"
            );
            assert!(
                reached.seasons.contains(&1),
                "{form:?} {rows:?}: {reached:?}"
            );
            assert!(reached.tabs.contains(&4), "{form:?} {rows:?}: {reached:?}");
        }

        focus.set_section(ids.get_title());
        focus.set_row(ids.get_title_episodes_row());
        focus.set_index(149);
        focus.set_item(149);
        focus.set_visible(true);
        pump.run_for(Duration::from_millis(300));
        reached.borrow_mut().episodes.clear();
        click_between(&pump, &ui, width, height / 2..height);
        if !reached.borrow().episodes.contains(&150) {
            click_between(&pump, &ui, width, height / 5..height / 2);
        }

        assert!(
            reached.borrow().episodes.contains(&150),
            "{form:?} {rows:?}"
        );
        assert!(!pump.window.has_active_animations(), "{form:?} {rows:?}");

        focus.set_visible(false);
        focus.set_row(-1);
        focus.set_index(-1);
        focus.set_item(-1);
        pump.step();
    }
}

#[test]
fn every_form_reaches_everything_in_a_small_window() {
    every_form_reaches_everything(1024, 640);
}

#[test]
fn every_form_reaches_everything_in_a_usual_window() {
    every_form_reaches_everything(1440, 900);
}

#[test]
fn every_form_tells_its_focus_order() {
    let (pump, ui, _context) = review_window(1440, 900);
    let ids = ui.global::<Ids>();
    let forms = ui.global::<TitleForms>();
    let actions = ids.get_title_actions_row();
    let seasons = ids.get_title_seasons_row();
    let tabs = ids.get_title_tabs_row();
    let episodes = ids.get_title_episodes_row();

    show_series(&ui, still(120));
    for (form, expected) in [
        (TitleForm::Refined, [actions, seasons, tabs, episodes]),
        (TitleForm::Cinema, [actions, seasons, episodes, tabs]),
        (TitleForm::Type, [actions, tabs, seasons, episodes]),
    ] {
        choose_form(&ui, form);
        pump.step();
        pump.step();

        let order = forms
            .get_order()
            .iter()
            .filter(|row| expected.contains(row))
            .collect::<Vec<_>>();

        assert_eq!(order, expected, "{form:?}");
        assert_eq!(forms.get_across(), form == TitleForm::Cinema, "{form:?}");
    }
}

#[test]
fn table_rows_stand_in_one_column() {
    let (pump, ui, _context) = review_window(1440, 900);
    let look = ui.global::<Look>();
    let forms = ui.global::<TitleForms>();

    let columns = |rows| {
        look.set_episodes(rows);
        pump.step();
        pump.step();
        forms.get_columns()
    };

    show_series(&ui, still(120));

    assert_eq!(columns(EpisodeForm::Columns), 2);
    assert_eq!(columns(EpisodeForm::Table), 1);
}

#[test]
fn source_panel_keeps_its_rows_until_it_has_left() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<TitleData>();
    let browser = ui.global::<StreamingData>();
    let closed = Rc::new(Cell::new(0));
    let count = closed.clone();
    let advance = |frames| {
        for _ in 0..frames {
            pump.step();
        }
    };

    ui.global::<Motion>().set_live(true);
    show_series(&ui, still(120));
    data.on_sources_closed(move || count.set(count.get() + 1));
    browser.set_available(true);
    set_releases(&ui, 2);
    data.set_source_drawer(true);
    advance(60);

    assert_eq!(closed.get(), 0);

    data.set_source_drawer(false);
    advance(3);

    assert_eq!(closed.get(), 0);

    advance(30);

    assert_eq!(closed.get(), 1);
}

fn title_with_cinema_form(width: u32, height: u32) -> (Pump, AppWindow, SlintContext) {
    let (pump, ui, context) = review_window(width, height);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.global::<WatchOrderData>().set_enabled(true);
    choose_form(&ui, TitleForm::Cinema);
    show_series(&ui, still(120));

    (pump, ui, context)
}

fn settle(pump: &Pump) {
    for _ in 0..4 {
        pump.step();
    }
}

#[test]
fn choosing_a_season_moves_its_episodes_back_to_the_one_to_watch() {
    let (pump, ui, _context) = title_with_cinema_form(1440, 900);
    let focus = ui.global::<FocusState>();
    let ids = ui.global::<Ids>();
    let first = || {
        all_labelled(&ui, "Play Episode 1, Outer reef, watched")
            .first()
            .map(|place| place.origin.x)
    };

    let reach = |row, index| {
        focus.set_section(ids.get_title());
        focus.set_row(row);
        focus.set_index(index);
        focus.set_item(index);
        focus.set_visible(true);
        settle(&pump);
    };

    settle(&pump);

    let start = first();

    reach(ids.get_title_episodes_row(), 149);
    reach(ids.get_title_seasons_row(), 1);

    assert!(start.is_some());
    assert_eq!(first(), None);

    ui.global::<TitleData>().set_season(1);
    settle(&pump);

    assert_eq!(first(), start);
}

#[test]
fn every_title_looks_for_its_related_ones_when_they_are_in_view_at_once() {
    let (pump, ui, _context) = title_with_cinema_form(2560, 1440);
    let data = ui.global::<TitleData>();
    let searches = Rc::new(Cell::new(0));
    let count = searches.clone();

    ui.global::<ShownTitle>()
        .on_section_seen(move || count.set(count.get() + 1));
    settle(&pump);

    assert_eq!(searches.get(), 1);

    data.set_header(TitleHeader {
        id: 701,
        ..data.get_header()
    });
    settle(&pump);

    assert_eq!(searches.get(), 2);
}

#[test]
fn a_title_page_does_not_scroll_behind_its_panels() {
    let (pump, ui, _context) = title_with_cinema_form(1440, 900);
    let data = ui.global::<TitleData>();

    let turn_wheel = || {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(200.0, 300.0),
            delta_x: 0.0,
            delta_y: -120.0,
        });
        settle(&pump);
        data.get_scroll()
    };

    data.set_episode_info_open(true);
    settle(&pump);

    assert_eq!(turn_wheel(), 0.0);

    data.set_episode_info_open(false);
    ui.global::<StreamingData>().set_available(true);
    set_releases(&ui, 2);
    data.set_source_drawer(true);
    settle(&pump);

    assert_eq!(turn_wheel(), 0.0);

    data.set_source_drawer(false);
    settle(&pump);

    assert!(turn_wheel() < 0.0);
}

fn title_strips(folder: &str, width: u32, height: u32) {
    let shots: Shots = motion_shots(folder, PhysicalSize::new(width, height)).unwrap();
    let data = shots.ui.global::<TitleData>();

    show_series(&shots.ui, still(120));
    shots.pump.run_for(Duration::from_secs(2));
    shots.take("show.png");

    data.set_expanded(true);
    shots.strip("description-open", 12);
    data.set_expanded(false);
    data.set_tab(4);
    shots.strip("details", 14);
    data.set_tab(0);
    data.set_season(1);
    shots.strip("season", 14);

    data.set_scroll(-4000.0);
    shots.pump.run_for(Duration::from_secs(1));
    shots.take("far-down.png");
    data.set_scroll(0.0);

    shots.ui.global::<StreamingData>().set_available(true);
    set_releases(&shots.ui, 2);
    data.set_source_drawer(true);
    shots.strip("sources-open", 12);
    data.set_source_drawer(false);
    shots.strip("sources-close", 6);
}

fn form_pictures(width: u32, height: u32) {
    let folder = format!("title-forms-{width}");
    let shots: Shots = motion_shots(&folder, PhysicalSize::new(width, height)).unwrap();
    let ui = &shots.ui;
    let data = ui.global::<TitleData>();
    let focus = ui.global::<FocusState>();
    let ids = ui.global::<Ids>();

    for form in FORMS {
        let take = |state: &str| {
            shots.pump.run_for(Duration::from_millis(900));
            shots.take(&format!("{form:?}-{state}.png"));
        };

        choose_form(ui, form);
        show_series(ui, still(120));
        take("show");

        data.set_scroll(-(height as f32) * 0.6);
        take("scrolled");
        data.set_scroll(0.0);

        focus.set_section(ids.get_title());
        focus.set_row(ids.get_title_episodes_row());
        focus.set_index(5);
        focus.set_item(5);
        focus.set_visible(true);
        take("focus");
        focus.set_visible(false);
        focus.set_row(-1);
        focus.set_index(-1);
        data.set_scroll(0.0);

        show_series(ui, Image::default());
        take("no-artwork");
    }
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_forms_small() {
    form_pictures(1024, 640);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_forms_wide() {
    form_pictures(1920, 1080);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_forms_large() {
    form_pictures(2560, 1440);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_page_wide() {
    title_strips("title-1920", 1920, 1080);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_page_regular() {
    title_strips("title-1440", 1440, 900);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_page_compact() {
    title_strips("title-1024", 1024, 640);
}

#[test]
fn choosing_a_section_below_the_episodes_brings_it_into_view() {
    let (pump, ui, _context) = review_window(1440, 900);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, still(120));
    choose_form(&ui, TitleForm::Cinema);
    pump.run_for(Duration::from_millis(300));

    let before = labelled(&ui, "Details").origin.y;

    click_labelled(&pump, &ui, "Details");
    pump.run_for(Duration::from_millis(300));

    let after = labelled(&ui, "Details").origin.y;

    assert!(after < before - 40.0, "{before} {after}");
}

#[test]
fn seasons_leave_before_they_slide_under_the_bar() {
    let (pump, ui, _context) = review_window(1440, 900);
    let seasons = || all_starting_with(&ui, "Season 1, ").len();

    show_series(&ui, still(120));
    choose_form(&ui, TitleForm::Refined);
    pump.run_for(Duration::from_millis(300));

    assert_eq!(seasons(), 1);

    ui.global::<TitleData>().set_scroll(-900.0);
    pump.run_for(Duration::from_millis(300));

    assert_eq!(seasons(), 0);
}
