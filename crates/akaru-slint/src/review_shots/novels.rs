use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{App, BookPosition, BookSource, PresenceMedia, novel_chapter_item};
use akaru_player::StoryboardStore;
use image::{Rgb, RgbImage};
use slint::{ComponentHandle, Model, PhysicalSize};
use tokio::runtime::Runtime;

use super::super::{Shots, review_window};
use crate::{
    AppWindow, DownloadPhase, Notice, NoticeKind, NovelsData, PageKind, ShellLayout,
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    keys::Pressed,
    navigation::Page,
    pages::{
        Command, Context, Controller, notice,
        novels::{NovelRequest, NovelsController, PATIENCE},
    },
    presence::{ReadingContext, ReadingKind},
};

fn landscape(path: &Path, tone: usize, wide: bool) {
    let (width, height) = if wide { (1120, 440) } else { (240, 360) };
    let colors = [
        [65, 138, 197],
        [201, 88, 85],
        [108, 80, 175],
        [52, 145, 137],
        [100, 121, 160],
        [204, 129, 83],
        [100, 161, 197],
    ];
    let sky = colors[tone % colors.len()];

    let image = RgbImage::from_fn(width, height, |x, y| {
        let u = x as f32 / width as f32;
        let v = y as f32 / height as f32;
        let phase = tone as f32 * 1.7;
        let sun = if wide {
            0.78
        } else {
            0.32 + (phase * 2.).sin().abs() * 0.4
        };
        let mut color = sky.map(|c| (c as f32 * (0.50 + v) + 60. * v) as u8);

        if ((u - sun) * width as f32 / height as f32).powi(2) + (v - 0.36).powi(2) < 0.014 {
            color = [255, 227, 181];
        } else if (x * 743 + y * 307 + x * y) % 941 == 7 {
            color = [238, 230, 211];
        }
        for layer in 0..4 {
            let t = layer as f32;
            let h = 0.46
                + t * 0.12
                + ((u + phase) * (8. + t) + t * 1.7).sin() * 0.08
                + (u * 24. + t + phase).sin() * 0.025;

            if v > h {
                color = sky.map(|c| (c as f32 * (0.80 - t * 0.20)) as u8);
            }
        }
        Rgb(color)
    });

    image.save(path).unwrap();
}

async fn install(app: &App, root: &Path, light: bool) -> String {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/extensions/novels");
    let assets = root.join("assets");

    fs::create_dir_all(&assets).unwrap();

    let mut manifest = fs::read_to_string(fixture.join("manifest.json")).unwrap();

    if light {
        manifest = manifest
            .replace("web-novel", "light-novel")
            .replace("lighthouse", "paper")
            .replace("Lighthouse Editions", "Paper Lantern Press");
    }
    fs::write(root.join("manifest.json"), manifest).unwrap();

    let provider = fs::read_to_string(fixture.join("provider.js"))
        .unwrap()
        .replace("class Provider", "class Catalogue");
    let variants = r#"
class Provider extends Catalogue {
    findNovel(id) {
        const book = super.findNovel(id);
        if (id === "letters") {
            for (const section of book.categories) delete section.parent;
        }
        if (id === "garden") {
            book.title = "Re:ZERO -Starting Life in Another World-";
            book.groups = $akaru.assets.readJson("groups.json");
            book.categories = $akaru.assets.readJson("sections.json");
        }
        return book;
    }

    findChapters(id) {
        const rows = super.findChapters(id);
        if (id !== "garden") return rows;
        const sections = this.findNovel(id).categories;
        const chapters = [];
        for (const section of sections) {
            if (sections.some(other => other.parent === section.id)) continue;
            for (const row of rows.slice(0, 12)) {
                const number = chapters.length + 1;
                chapters.push({ ...row, number, id: "saga-" + number, category: section.id });
            }
        }
        return chapters;
    }
}
"#;

    fs::write(root.join("provider.js"), provider + variants).unwrap();

    let art = std::env::var_os("AKARU_REVIEW_NOVEL_ART").map(PathBuf::from);
    let mut sections: Vec<akaru_app::NovelCategory> = serde_json::from_str(include_str!(
        "../../../../extensions/rezero-web-novel/categories.json"
    ))
    .unwrap();

    for section in sections
        .iter_mut()
        .filter(|section| section.parent.is_none())
    {
        let order = section.order.unwrap();

        for (field, url, fallback) in [
            ("cover", &mut section.cover, format!("{}.png", order % 7)),
            (
                "banner",
                &mut section.banner,
                if order % 2 == 0 {
                    "storm.png"
                } else {
                    "sky.png"
                }
                .to_owned(),
            ),
        ] {
            let extension = url.rsplit('.').next().unwrap();
            let name = format!("{}-{field}.{extension}", section.id);
            let image = if let Some(folder) = &art
                && !url.is_empty()
            {
                fs::copy(folder.join(&name), assets.join(&name)).unwrap();
                name
            } else {
                fallback
            };

            *url = format!("asset:{image}");
        }
    }

    fs::write(
        assets.join("groups.json"),
        include_bytes!("../../../../extensions/rezero-web-novel/groups.json"),
    )
    .unwrap();
    fs::write(
        assets.join("sections.json"),
        serde_json::to_vec(&sections).unwrap(),
    )
    .unwrap();
    for file in ["catalog.json", "chapter.html"] {
        fs::copy(fixture.join("assets").join(file), assets.join(file)).unwrap();
    }
    for i in 0..7 {
        landscape(
            &assets.join(format!("{i}.png")),
            i + if light { 3 } else { 0 },
            false,
        );
    }
    landscape(&assets.join("sky.png"), if light { 3 } else { 0 }, true);
    landscape(&assets.join("storm.png"), 1, true);

    let extensions = app.extensions().unwrap();
    let consent = extensions.prepare_folder(root.to_owned()).await.unwrap();
    let id = consent.entry().id.clone();

    extensions.approve(consent).unwrap();
    id
}

fn reading_context(ui: &AppWindow, app: Arc<App>, runtime: &Runtime, root: &Path) -> Rc<Context> {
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

#[test]
fn other_books_do_not_wait_for_a_slow_catalogue() {
    let output = std::env::var_os("AKARU_REVIEW_SHOTS").map(PathBuf::from);
    let size = PhysicalSize::new(1280, 800);
    let (pump, ui, _context) = review_window(size.width, size.height);
    let runtime = Runtime::new().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let app = Arc::new(App::synthetic().unwrap());

    runtime.block_on(async {
        let profile = app.create_profile("Fixture".into(), None).await.unwrap();

        app.switch_profile(profile.id, None).await.unwrap();
        install(&app, &root.join("light"), true).await;
    });

    let ctx = reading_context(&ui, app, &runtime, root);
    let shots = Shots {
        pump,
        ui,
        output: output.clone().unwrap_or_else(|| root.to_owned()),
        size,
    };
    let data = shots.ui.global::<NovelsData>();

    shots.ui.set_page(PageKind::Novels);

    let page = NovelsController::open(&ctx, &shots.ui, Default::default()).unwrap();

    let start = Instant::now();

    while data
        .get_shelves()
        .row_data(0)
        .is_none_or(|shelf| shelf.loading)
    {
        shots.pump.run_for(Duration::from_millis(16));

        assert!(start.elapsed() < Duration::from_secs(12));
    }

    shots.pump.pass(PATIENCE);
    page.wait_for_a_slow_catalogue(&shots.ui);
    shots.pump.pass(PATIENCE / 2);

    assert_eq!(data.get_notice(), notice::loading());

    shots.pump.pass(PATIENCE);

    let shelves = data.get_shelves();

    let last = shelves.row_count() - 1;
    let ready = shelves.row_data(last).unwrap();

    assert_eq!(data.get_notice(), Notice::default());
    assert_eq!(ready.title, "Paper Lantern Press");
    assert!(ready.posters.row_count() > 0);
    assert!(
        shelves
            .iter()
            .enumerate()
            .all(|(index, shelf)| shelf.loading == (index < last))
    );

    if output.is_some() {
        fs::create_dir_all(&shots.output).unwrap();
        shots.pump.run_for(Duration::from_secs(1));
        shots.take("novels-without-catalogue.png");
    }
}

#[test]
fn review_novels() {
    let output = std::env::var_os("AKARU_REVIEW_SHOTS").map(PathBuf::from);
    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1024x640".into());
    let (w, h) = dimensions.split_once('x').unwrap();

    let size = PhysicalSize::new(w.parse().unwrap(), h.parse().unwrap());
    let (pump, ui, _context) = review_window(size.width, size.height);
    let runtime = Runtime::new().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let app = Arc::new(App::synthetic().unwrap());

    runtime.block_on(async {
        let profile = app.create_profile("Fixture".into(), None).await.unwrap();

        app.switch_profile(profile.id, None).await.unwrap();
        install(&app, &root.join("light"), true).await;

        let id = install(&app, &root.join("web"), false).await;
        let (novel, chapters) = app.novel(&id, "atlas").await.unwrap();
        let reading = app.reading_profile().unwrap();

        let (saga, parts) = app.novel(&id, "garden").await.unwrap();

        for (index, chapter) in parts
            .iter()
            .filter(|chapter| chapter.category.as_deref() == Some("arc-7-phase-2"))
            .take(6)
            .enumerate()
        {
            let key = novel_chapter_item(&id, &saga, chapter).key;

            reading
                .save_book_position(&key, BookPosition::default(), index < 5)
                .unwrap();
        }

        for (index, chapter) in chapters.iter().take(2).enumerate() {
            let key = novel_chapter_item(&id, &novel, chapter).key;

            reading
                .save_book_position(&key, BookPosition::default(), index == 0)
                .unwrap();
        }
    });

    let ctx = reading_context(&ui, app, &runtime, root);
    let command = Rc::new(RefCell::new(None));
    let next = command.clone();
    let shots = Shots {
        pump,
        ui,
        output: output.clone().unwrap_or_else(|| root.to_owned()),
        size,
    };
    let ui = &shots.ui;
    let data = ui.global::<NovelsData>();

    let wait = |ready: &dyn Fn() -> bool| {
        let start = Instant::now();

        while !ready() {
            shots.pump.run_for(Duration::from_millis(16));

            assert!(
                start.elapsed() < Duration::from_secs(12),
                "{}",
                data.get_notice().title
            );
        }
    };
    let capture = |name| {
        if output.is_some() {
            fs::create_dir_all(&shots.output).unwrap();
            for _ in 0..60 {
                shots.pump.step();
            }
            shots.take(&format!("novels-{name}-{dimensions}.png"));
        }
    };

    ctx.set_navigator(move |action| {
        next.replace(Some(action));
    });
    ui.set_page(PageKind::Novels);
    ui.set_rail_current(Page::Novels.rail_key());

    let home = NovelsController::open(&ctx, ui, Default::default()).unwrap();
    let loaded = || {
        data.get_banner().size().width > 0
            && data.get_shelves().row_data(0).is_some_and(|shelf| {
                shelf.posters.row_count() == 7
                    && shelf
                        .posters
                        .iter()
                        .take(5)
                        .all(|poster| poster.cover.size().width > 0)
            })
    };

    wait(&loaded);

    assert_eq!(
        data.get_shelves().row_data(0).unwrap().title,
        "Paper Lantern Press"
    );

    capture("light");
    ui.set_live_tv_enabled(true);
    data.invoke_browse(1, "".into());
    wait(&loaded);

    assert_eq!(
        data.get_shelves().row_data(0).unwrap().title,
        "Lighthouse Editions"
    );

    capture("web");
    data.invoke_select(0);
    wait(&|| command.borrow().is_some());
    drop(home);

    let Some(Command::Open(Page::Novel(request))) = command.take() else {
        panic!("Expected a novel")
    };
    let crate::pages::novels::NovelRequest::Provider { provider, item, .. } = request.as_ref()
    else {
        panic!("Expected a provider entry")
    };

    let variant = |id: &str| {
        let mut item = item.clone();

        item.id = id.into();
        NovelRequest::Provider {
            provider: provider.clone(),
            item,
            view: Default::default(),
        }
    };
    let saga = variant("garden");
    let flat = variant("letters");
    let media = PresenceMedia::novel(provider, &item.id, [42]);
    let discord = ui.global::<crate::DiscordData>();

    assert!(!discord.get_enabled());

    discord.set_enabled(true);

    let _entry = NovelsController::open(&ctx, ui, *request).unwrap();

    wait(&|| {
        data.get_chapters().row_count() == 10
            && data.get_banner().size().width > 0
            && data.get_cover().size().width > 0
    });

    assert_eq!(data.get_categories().row_count(), 2);
    assert_eq!(data.get_parts().row_count(), 2);
    assert_eq!(data.get_total(), 24);
    assert_eq!(data.get_read_label(), "Continue chapter 2");
    assert_eq!(data.get_read_count(), 1);
    assert_eq!(data.get_available_count(), 24);
    assert_eq!(data.get_category_labels().row_count(), 2);
    assert_eq!(data.get_states().row_data(0).unwrap(), "Read");
    assert_eq!(data.get_states().row_data(1).unwrap(), "In progress");
    assert_eq!(data.get_pages(), 3);

    assert!(!discord.get_hidden());

    capture("incognito-shared");
    discord.invoke_toggle();
    wait(&|| !discord.get_saving());

    assert!(discord.get_hidden());
    assert!(ctx.app.private_media().unwrap().contains(&media));

    capture("incognito-hidden");
    discord.invoke_toggle();
    wait(&|| !discord.get_saving());

    assert!(!discord.get_hidden());
    assert!(!ctx.app.private_media().unwrap().contains(&media));

    discord.set_enabled(false);
    capture("departure");

    let mut settings = ctx.app.download_settings();
    let rows = data.get_chapters();
    let chapter = rows.row_data(2).unwrap();
    let other = rows.row_data(3).unwrap();
    let phase = || rows.row_data(2).unwrap().transfer.phase;

    settings.custom_root = Some(root.join("downloads"));
    ctx.app.set_download_settings(settings).unwrap();
    data.invoke_download(chapter.index);

    assert_eq!(phase(), DownloadPhase::Queued);

    wait(&|| phase() == DownloadPhase::Done);

    assert_eq!(data.get_chapters(), rows);
    assert_eq!(rows.row_data(3).unwrap(), other);
    assert!(ctx.app.saved_book(chapter.transfer.key.as_str()).is_some());

    ctx.app
        .remove_download(chapter.transfer.key.as_str())
        .unwrap();
    wait(&|| phase() == DownloadPhase::Idle);

    assert_eq!(data.get_chapters(), rows);
    assert_eq!(rows.row_data(3).unwrap(), other);

    data.invoke_read(-1);
    wait(&|| command.borrow().is_some());

    let Some(Command::Open(Page::BookReader(request))) = command.take() else {
        panic!("Expected a reader")
    };

    assert!(
        matches!(request.item.source, BookSource::Chapter { chapter, .. } if chapter == "atlas-2")
    );
    assert_eq!(
        request.reading,
        ReadingContext {
            media,
            kind: ReadingKind::WebNovel,
            work: Some("The Midnight Atlas".into()),
            part: Some("Departure".into()),
            artwork: None,
            anilist: None,
        }
    );

    data.invoke_search("".into(), true);

    assert_eq!(data.get_total(), 23);

    data.invoke_paginate(2);

    assert_eq!(data.get_chapters().row_count(), 3);

    data.invoke_search("last light".into(), true);

    assert_eq!(data.get_chapters().row_count(), 2);
    assert_eq!(data.get_page(), 0);

    let first = data.get_banner();

    data.invoke_choose(1);
    wait(&|| {
        data.get_banner().size().width > 0
            && data.get_cover().size().width > 0
            && data.get_banner() != first
    });

    assert_eq!(data.get_chapters().row_data(0).unwrap().number, "13");
    assert!(data.get_description().contains("storm"));

    capture("storm");
    drop(_entry);

    ui.global::<ShellLayout>()
        .set_reduced_motion(size.width == 1024);

    let loaded = || {
        data.get_chapters().row_count() > 0
            && data.get_banner().size().width > 0
            && data.get_cover().size().width > 0
    };
    let entry = NovelsController::open(&ctx, ui, saga.clone()).unwrap();

    wait(&loaded);

    assert_eq!(data.get_groups().row_count(), 5);
    assert_eq!(data.get_group(), 0);
    assert_eq!(data.get_categories().row_count(), 10);
    assert_eq!(data.get_category(), 6);
    assert_eq!(data.get_parts().row_count(), 10);
    assert_eq!(data.get_part(), 2);
    assert_eq!(data.get_total(), 12);
    assert!(data.get_description().contains("jungle"));

    let cover = data.get_cover();
    let banner = data.get_banner();
    let synopsis = data.get_description();

    capture("arc-parts");
    data.invoke_choose_part(0);

    assert_eq!(data.get_total(), 108);
    assert_eq!(data.get_cover(), cover);
    assert_eq!(data.get_banner(), banner);
    assert_eq!(data.get_description(), synopsis);

    capture("arc-all");
    data.invoke_read(-1);
    wait(&|| command.borrow().is_some());

    assert_eq!(data.get_part(), 2);
    assert!(matches!(
        command.take(),
        Some(Command::Open(Page::BookReader(_)))
    ));

    data.invoke_open_picker();
    wait(&|| {
        data.get_categories()
            .iter()
            .all(|section| section.cover.size().width > 0)
    });

    assert_eq!(data.get_highlight(), 6);

    capture("arc-picker");

    let press = |key| entry.key(ui, &Pressed::plain(crate::keys::named(key).unwrap()));

    assert_eq!(press("down"), Some(true));
    assert_eq!(data.get_highlight(), 7);
    assert_eq!(press("escape"), Some(true));
    assert!(!data.get_picker_open());

    data.invoke_choose_group(1);
    wait(&loaded);

    assert_eq!(data.get_group(), 1);
    assert_eq!(data.get_categories().row_count(), 9);
    assert_eq!(data.get_parts().row_count(), 1);

    capture("group-if");

    data.invoke_open_picker();
    wait(&|| {
        data.get_categories()
            .iter()
            .all(|section| section.cover.size().width > 0)
    });

    assert_eq!(data.get_matches().row_count(), 9);

    capture("group-if-picker");

    assert_eq!(press("escape"), Some(true));

    data.invoke_choose_group(3);
    wait(&loaded);

    assert_eq!(data.get_group(), 3);
    assert_eq!(data.get_categories().row_count(), 1);
    assert_eq!(data.get_parts().row_count(), 4);

    capture("group-tanpenshuu");

    data.invoke_choose_group(0);
    wait(&loaded);

    assert_eq!(data.get_group(), 0);

    data.invoke_open_picker();
    data.invoke_find_category("TURBULENT".into());

    assert_eq!(data.get_matches().row_count(), 1);
    assert_eq!(press("enter"), Some(true));
    assert_eq!(data.get_category(), 1);
    assert_eq!(data.get_parts().row_count(), 1);
    assert!(!data.get_picker_open());

    wait(&loaded);
    capture("arc-single");
    drop(entry);

    let reopened = NovelsController::open(&ctx, ui, saga.clone()).unwrap();

    wait(&loaded);

    assert_eq!(data.get_group(), 0);
    assert_eq!(data.get_category(), 1);

    drop(reopened);

    let undivided = NovelsController::open(&ctx, ui, flat).unwrap();

    wait(&loaded);

    assert_eq!(data.get_groups().row_count(), 0);
    assert_eq!(data.get_categories().row_count(), 3);
    assert_eq!(data.get_parts().row_count(), 1);
    assert_eq!(data.get_total(), 12);

    capture("flat");
    drop(undivided);
    ctx.app.set_offline_mode(true).unwrap();

    let _offline = NovelsController::open(&ctx, ui, saga).unwrap();

    wait(&|| data.get_notice().kind == NoticeKind::Offline);

    assert_eq!(data.get_notice(), notice::offline());
    assert_eq!(data.get_chapters().row_count(), 0);

    capture("offline");
}
