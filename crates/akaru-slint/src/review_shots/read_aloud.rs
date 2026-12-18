use std::{cell::RefCell, path::PathBuf, rc::Rc};

use akaru_app::{
    BookSettings, BookTheme, ProfileSettings, TtsModelView, TtsSettings,
    settings::{ThemePreset, ThemeScheme},
};
use akaru_tts::{Gpu, HardwareProfile, InstallState, assess, catalog};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, VecModel,
    platform::{PointerEventButton, WindowEvent},
};

use super::{Shots, review_window};
use crate::{
    AppWindow, BookParagraphData, BookReaderData, Options, PageKind, SettingsData, SettingsPanel,
    TtsData, TtsPanel, TtsVoiceRow,
    pages::{book_reader::set_book_appearance, read_aloud::view},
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
            let (fit, checks) = assess(spec, &hardware);

            let mut row = view::model_row(
                &TtsModelView {
                    spec,
                    state: InstallState::Missing,
                    fit,
                    checks,
                },
                &hardware,
            );
            let voices: Vec<_> = [
                ("Willow", "English  ·  American  ·  Female"),
                ("Cedar", "English  ·  British  ·  Male"),
                ("Birch", "English  ·  Australian  ·  Female"),
                ("Juniper", "French  ·  France  ·  Female"),
                ("Cypress", "Spanish  ·  Spain  ·  Male"),
            ]
            .into_iter()
            .map(|(name, detail)| TtsVoiceRow {
                name: name.into(),
                detail: detail.into(),
            })
            .collect();
            let size = ["336 MB", "1.5 GB", "4.2 GB"][index];

            row.details = format!("{size}  ·  {}", spec.license).into();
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
    view::preferences(&data, &TtsSettings::default());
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
    ui.set_menu_current(-1);
    settings.set_panel(panel);
    settings.set_rows(ModelRc::new(VecModel::from(
        crate::pages::settings::reading_rows(Default::default(), Default::default()),
    )));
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
    row.status = "Installed  ·  1.5 GB".into();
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
