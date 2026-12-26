use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use akaru_app::{
    App, Book, BookPosition, BookSettings, BookTheme, ProfileSettings, TtsModelView, TtsSettings,
    settings::{ThemePreset, ThemeScheme},
};
use akaru_player::StoryboardStore;
use akaru_tts::{Gpu, HardwareProfile, InstallState, catalog};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, VecModel,
    platform::{PointerEventButton, WindowEvent},
};
use tokio::runtime::Builder;

use super::{Shots, idle::every_style::hold_in_hand, review_window};
use crate::{
    AppWindow, BookParagraphData, BookReaderData, Options, PageKind, SettingsData, SettingsPanel,
    TtsData, TtsPanel, TtsVoiceRow,
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    pages::{
        Context,
        book_reader::set_book_appearance,
        read_aloud::{
            self,
            view::{self, Shown},
        },
    },
};

fn fixture(ui: &AppWindow) {
    let hardware = HardwareProfile {
        memory_total: 6 << 30,
        threads: 8,
        disk_free: 24 << 30,
        gpus: vec![Gpu {
            name: "Graphics".into(),
            memory: Some(3 << 30),
        }],
        ..Default::default()
    };
    let data = ui.global::<TtsData>();
    let rows = catalog()
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let mut row = view::model_row(
                &TtsModelView::downloadable(spec, InstallState::Missing, &hardware),
                &hardware,
                Shown::Familiar,
            );
            let voices: Vec<_> = [
                ("Willow", "English · American · Female"),
                ("Cedar", "English · British · Male"),
                ("Birch", "English · Australian · Female"),
                ("Juniper", "French · France · Female"),
                ("Cypress", "Spanish · Spain · Male"),
            ]
            .into_iter()
            .map(|(name, detail)| TtsVoiceRow {
                name: name.into(),
                detail: detail.into(),
            })
            .collect();
            let size = ["336 MB", "1.5 GB", "4.2 GB"][index];

            row.details = format!("{size} · {}", spec.license).into();
            row.status = "Not downloaded".into();
            row.issue = if index == 2 {
                "Not enough memory. Try a smaller model."
            } else {
                ""
            }
            .into();
            row.voices = ModelRc::new(VecModel::from(voices));
            row
        })
        .collect::<Vec<_>>();

    let mut appearance = ProfileSettings::default();

    appearance.interface.theme.preset = ThemePreset::Default;
    crate::appearance::apply(ui, &appearance, &[]);
    data.set_models(ModelRc::new(VecModel::from(rows)));
    view::preferences(&data, &TtsSettings::default(), false);
    data.set_reader(true);
    data.set_selected(1);
    data.set_panel(TtsPanel::Models);

    let book = ui.global::<BookReaderData>();
    let blocks: Vec<_> = [
        "The crossing",
        "In the last hour before dawn the wind returned. It came in little breaths at first, just enough to stir the canvas and set the halyards tapping against the mast.",
        "Beyond the headland, the lanterns burned yellow through the mist. One by one the lights slipped out of view, until only the last point of gold remained above the water.",
        "The chart lay open on the deck. A thin blue line wound between the shoals, stopped just short of the reef and began again on the other side.",
        "For a long while the only sound was the sea.",
        "Then a bell rang twice in the distance. The crew turned to look at the empty horizon.",
    ].into_iter().enumerate().map(|(i, text)| BookParagraphData { text: text.into(), kind: i32::from(i == 0), ..Default::default() }).collect();

    book.set_can_narrate(true);
    book.set_title("The island beyond the reef".into());
    book.set_chapter("The crossing".into());
    book.set_place("The crossing".into());
    book.set_has_next(true);
    book.set_contents(ModelRc::new(VecModel::from(vec![
        "The harbour".into(),
        "The crossing".into(),
        "The island".into(),
    ])));
    book.set_toc_index(1);
    book.set_percent(36);
    book.set_blocks(ModelRc::new(VecModel::from(blocks)));
    set_book_appearance(&book, BookSettings::default());
    ui.set_page(PageKind::BookReader);
}

fn settings(ui: &AppWindow) {
    let settings = ui.global::<SettingsData>();
    let panel = SettingsPanel::Reading;
    let (heading, description) = crate::pages::settings::heading(panel);

    ui.set_page(PageKind::Settings);
    ui.set_rail_current(crate::navigation::RAIL_SETTINGS);
    settings.set_panel(panel);
    crate::pages::settings::present(
        ui,
        panel,
        crate::pages::settings::reading_rows(Default::default(), Default::default()),
    );
    settings.set_heading(heading.into());
    settings.set_description(description.into());

    let data = ui.global::<TtsData>();

    data.set_reader(false);
    data.set_panel(TtsPanel::Settings);
}

#[test]
#[ignore = "renders the read aloud review set"]
fn review_read_aloud() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());
    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let options = Options::parse(["--size".to_owned(), dimensions].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };

    draw(&shots);
}

#[test]
#[ignore = "renders the read aloud sheets of a phone"]
fn review_read_aloud_phone() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap()).join("touch-aloud");
    let size = PhysicalSize::new(390, 844);

    std::fs::create_dir_all(&output).unwrap();

    let (pump, ui, _context) = review_window(size.width, size.height);

    hold_in_hand(&pump, &ui, size);
    draw(&Shots {
        pump,
        ui,
        output,
        size,
    });
}

fn draw(shots: &Shots) {
    let ui = &shots.ui;
    let data = ui.global::<TtsData>();
    let book = ui.global::<BookReaderData>();

    fixture(ui);
    shots.take("tts-setup.png");

    let rows = data.get_models();
    let mut row = rows.row_data(1).unwrap();

    view::progress(&mut row, 609 << 20, 1536 << 20, true);
    rows.set_row_data(1, row.clone());
    shots.take("tts-download.png");
    settings(ui);
    shots.take("tts-downloading-settings.png");
    ui.set_page(PageKind::BookReader);
    data.set_reader(true);
    row.installed = true;
    row.downloading = false;
    row.status = "Installed · 1.5 GB".into();
    rows.set_row_data(1, row);
    data.set_active(1);
    data.set_voice(0);
    data.set_voice_name("Willow".into());
    data.set_panel(TtsPanel::Voices);
    shots.take("tts-voices.png");
    settings(ui);
    shots.take("tts-settings.png");
    data.set_advanced(true);
    shots.take("tts-advanced.png");
    data.set_picker(true);
    shots.take("tts-colour.png");
    data.set_picker(false);
    data.set_panel(TtsPanel::Closed);
    ui.set_page(PageKind::BookReader);
    data.set_controls(true);
    data.set_reader(true);
    data.set_playing(true);
    data.set_section(0);
    shots.pump.step();
    data.set_paragraph(2);
    data.set_start(25);
    data.set_end(33);
    for (theme, name) in [
        (BookTheme::Dark, "tts-dark.png"),
        (BookTheme::Light, "tts-light.png"),
    ] {
        let mut settings = ProfileSettings::default();

        settings.interface.theme.preset = ThemePreset::Default;
        if theme == BookTheme::Light {
            settings.interface.theme.scheme = ThemeScheme::Light;
        }
        crate::appearance::apply(ui, &settings, &[]);
        set_book_appearance(
            &book,
            BookSettings {
                theme,
                font_size: 21,
                ..Default::default()
            },
        );
        shots.take(name);
    }
}

#[test]
fn choose_a_model_expand_advanced_and_apply_a_highlight_colour() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<TtsData>();
    let chosen = Rc::new(RefCell::new(String::new()));
    let output = chosen.clone();

    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        pump.step();
        pump.step();
    };

    data.on_color_picked(move |hex| *output.borrow_mut() = hex.to_string());
    fixture(&ui);
    pump.step();
    pump.step();
    click(380., 320.);

    assert_eq!(data.get_selected(), 0);

    settings(&ui);
    pump.step();
    pump.step();

    assert!(!data.get_advanced());

    click(425., 630.);

    assert!(data.get_advanced());

    click(940., 440.);

    assert!(data.get_picker());

    click(570., 410.);
    click(860., 500.);

    assert!(!data.get_picker());
    assert_eq!(chosen.borrow().len(), 7);
}

#[test]
fn names_are_corrected_one_after_the_other_in_a_small_window() {
    let (pump, ui, _context) = review_window(1024, 640);
    let data = ui.global::<TtsData>();
    let corrected = Rc::new(RefCell::new(Vec::new()));
    let output = corrected.clone();

    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        pump.step();
    };
    let write = |text: &str| {
        for letter in text.chars() {
            let text = letter.to_string();

            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        }
        pump.step();
    };

    data.on_correct(move |written, spoken, novel| {
        output
            .borrow_mut()
            .push((written.to_string(), spoken.to_string(), novel));
    });
    fixture(&ui);
    settings(&ui);
    data.set_pronouncing(true);
    pump.pass(Duration::from_millis(900));

    click(300., 446.);
    write("The Keepers of the Long Harbour Light");
    click(500., 446.);
    write("Vahl");
    write("\n");
    write("Rem");
    click(500., 446.);
    write("Remm");
    write("\n");

    assert_eq!(
        *corrected.borrow(),
        [
            (
                "The Keepers of the Long Harbour Light".to_owned(),
                "Vahl".to_owned(),
                false
            ),
            ("Rem".to_owned(), "Remm".to_owned(), false),
        ]
    );
}

fn choose_sentence(width: u32, height: u32, scroll: bool) {
    let output = std::env::var_os("AKARU_REVIEW_SHOTS").map(PathBuf::from);
    let (pump, ui, _context) = review_window(width, height);
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let app = Arc::new(App::synthetic().unwrap());

    let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let ctx = Context::new(
        &ui,
        app.clone(),
        runtime.handle().clone(),
        Cards::new(artwork, Frames::open(root.join("frames"))),
        StoryboardStore::new(root.join("storyboards"), 0),
        None,
        true,
    );
    let capture = output.is_some();
    let shots = Shots {
        pump,
        ui,
        output: output.unwrap_or_else(|| root.to_owned()),
        size: PhysicalSize::new(width, height),
    };
    let ui = &shots.ui;
    let data = ui.global::<TtsData>();
    let reader = ui.global::<BookReaderData>();

    fixture(ui);

    let blocks = reader.get_blocks().iter().take(5).collect::<Vec<_>>();
    let html = blocks
        .iter()
        .map(|row| format!("<p>{}</p>", row.text))
        .collect::<String>();
    let book = Arc::new(Book::from_html("Test".into(), &html).unwrap());
    let rows = data.get_models();
    let mut model = rows.row_data(1).unwrap();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    let source = book.clone();
    let weak = Rc::downgrade(&ctx);

    reader.on_action(move |action| {
        if action == "narrate" {
            let ctx = weak.upgrade().unwrap();
            let ui = ctx.ui.upgrade().unwrap();

            read_aloud::start(&ctx, &ui, source.clone(), BookPosition::default(), 0);
        } else {
            recorded.borrow_mut().push(action.to_string());
        }
    });
    read_aloud::bind_book(&ctx, ui, &book);
    reader.set_blocks(ModelRc::new(VecModel::from(blocks)));
    reader.set_font_size(21.);
    reader.set_scroll(scroll);
    data.set_active(1);
    data.set_voice(0);
    data.set_voice_name("Willow".into());
    data.set_panel(TtsPanel::Closed);
    data.set_controls(true);
    shots.pump.step();
    shots.pump.step();

    let left = width as f32 / 2. - 360.;
    let hover = |x, y| {
        let position = LogicalPosition::new(x, y);

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        shots.pump.step();
    };
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        hover(x, y);
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        shots.pump.step();
        shots.pump.step();
    };

    click(left + 40., 146.);

    assert_eq!(read_aloud::speech_position(&ctx), None);

    model.installed = true;
    rows.set_row_data(1, model);
    reader.set_can_narrate(false);
    click(left + 40., 146.);
    reader.set_can_narrate(true);
    data.set_controls(false);
    click(left + 40., 146.);
    data.set_controls(true);
    click(width as f32 - 24., 146.);

    assert_eq!(read_aloud::speech_position(&ctx), None);

    if scroll {
        assert!(actions.borrow().is_empty());
    } else {
        assert_eq!(
            *actions.borrow(),
            ["previous", "previous", "previous", "next"]
        );
    }

    actions.borrow_mut().clear();
    data.set_highlight(false);
    data.set_follow(true);
    hover(left + 130., 184.);
    if capture {
        shots.take(&format!("hover-{width}x{height}.png"));
    }
    click(left + 130., 184.);
    hover(12., 44.);

    let start = "In the last hour before dawn the wind returned. ".len();
    let selected = Some((BookPosition { spine: 0, block: 1 }, start));

    assert_eq!(read_aloud::speech_position(&ctx), selected);
    assert!(data.get_queued());
    assert!(!data.get_playing());
    assert_eq!(data.get_start(), start as i32);
    assert_eq!(data.get_end(), book.spine[0].blocks[1].text.len() as i32);

    if capture {
        shots.take(&format!("chosen-{width}x{height}.png"));
    }

    data.invoke_command("play".into(), 0);

    assert!(data.get_playing());
    assert!(!data.get_queued());
    assert_eq!(read_aloud::speech_position(&ctx), selected);

    click(left + 40., 146.);

    assert!(data.get_playing());
    assert!(data.get_preparing());
    assert_eq!(
        read_aloud::speech_position(&ctx),
        Some((BookPosition { spine: 0, block: 1 }, 0))
    );

    data.invoke_command("play".into(), 0);

    assert!(!data.get_playing());

    data.set_follow(false);

    let paused = Some((BookPosition { spine: 0, block: 2 }, 0));

    let reached = (200_u16..400).step_by(4).any(|down| {
        click(left + 150., f32::from(down));
        read_aloud::speech_position(&ctx) == paused
    });

    assert!(reached, "no line begins the third paragraph");

    actions.borrow_mut().clear();

    assert!(data.get_queued());
    assert!(!data.get_playing());
    assert!(!data.get_preparing());

    data.invoke_command("play".into(), 0);

    assert!(data.get_playing());
    assert_eq!(read_aloud::speech_position(&ctx), paused);
    assert!(actions.borrow().is_empty());

    data.invoke_command("stop".into(), 0);

    assert_eq!(read_aloud::speech_position(&ctx), None);
    assert!(!data.get_queued());

    runtime.block_on(app.shutdown());
}

#[test]
fn choose_a_sentence_in_paged_mode() {
    choose_sentence(1440, 900, false);
}

#[test]
fn choose_a_sentence_in_scroll_mode() {
    choose_sentence(1024, 640, true);
}

pub(super) fn reading_motion(shots: &Shots) {
    use super::reading_shots::take;

    let ui = &shots.ui;
    let data = ui.global::<TtsData>();
    let book = ui.global::<BookReaderData>();
    let layout = ui.global::<crate::ShellLayout>();
    let reduced = layout.get_reduced_motion();

    fixture(ui);
    layout.set_reduced_motion(reduced);
    take(shots, "tts-setup.png");

    let rows = data.get_models();
    let mut row = rows.row_data(1).unwrap();

    row.installed = true;
    row.status = "Installed · 1.5 GB".into();
    rows.set_row_data(1, row);
    data.set_active(1);
    data.set_voice(0);
    data.set_voice_name("Willow".into());
    data.set_panel(TtsPanel::Voices);
    take(shots, "tts-voices.png");
    data.set_panel(TtsPanel::Settings);
    take(shots, "tts-settings.png");
    data.set_advanced(true);
    take(shots, "tts-advanced.png");
    data.set_picker(true);
    take(shots, "tts-colour.png");
    data.set_picker(false);
    data.set_panel(TtsPanel::Closed);
    data.set_controls(true);
    data.set_reader(true);
    data.set_playing(true);
    data.set_section(0);
    book.set_font_size(21.);
    data.set_paragraph(1);
    data.set_start(3);
    data.set_end(6);
    take(shots, "tts-reader.png");
    data.set_paragraph(2);
    data.set_start(25);
    data.set_end(33);
    if shots.size.width == 1024 {
        shots.strip("spoken-line", 10);
    }
    take(shots, "tts-next.png");
}
