use akaru_stage::{
    Service,
    words::{CHAPTERS, PAGES},
};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone, stream::add_extensions, track::connect_anilist,
};
use crate::{DownloadPhase, MangaData, MangaImage, MangaReaderData, PageKind, navigation::Page};

const ALONE: &str = "manga";

fn reads_and_keeps(size: PhysicalSize) {
    let mut live = Live::new(size);

    let ui = live.ui.clone_strong();
    let manga = ui.global::<MangaData>();
    let reader = ui.global::<MangaReaderData>();
    let (width, height) = (size.width as f32, size.height as f32);

    let middle = LogicalPoint::new(width * 0.5, height * 0.5);
    let left = LogicalPoint::new(width * 0.15, height * 0.5);
    let right = LogicalPoint::new(width * 0.85, height * 0.5);
    let abreast = if live.lies() { 2 } else { 1 };
    let saved = || {
        manga
            .get_chapter_rows()
            .iter()
            .find(|row| row.transfer.phase == DownloadPhase::Done)
            .map(|row| row.name.to_string())
    };
    let loaded = |pages: ModelRc<MangaImage>, count: usize| {
        ui.get_page() == PageKind::MangaReader
            && pages.row_count() == count
            && pages.iter().next().is_some_and(|page| page.loaded)
    };

    let reads =
        |page: usize| reader.get_page() == page as i32 && loaded(reader.get_spread(), abreast);

    live.stage.welcome(&[Service::Pages]);
    live.stage.send_slowly(true);
    add_extensions(&live, &["manga"]);
    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Manga"));

    live.until("the manga", || live.ui.get_page() == PageKind::Manga);
    live.rest();
    live.take("live", "manga");
    live.press_named("Details");
    live.until("the chapters", || {
        live.ui.get_page() == PageKind::MangaTitle
            && manga.get_chapter_rows().row_count() == CHAPTERS
    });
    live.rest();
    live.take("live", "manga-title");
    live.open_named("Download");
    live.until("the ring", || {
        live.offered()
            .iter()
            .any(|name| name.ends_with("% · Open Downloads") && !name.starts_with("0%"))
    });
    live.take("live", "manga-ring");
    live.until("the saved chapter", || saved().is_some());
    live.rest();
    live.take("live", "manga-saved");
    live.stage.close(Service::Pages);
    live.open_named(&saved().unwrap());
    live.until("the first page", || reads(0));
    live.rest();
    live.take("live", "manga-page");

    assert!(reader.get_rtl());

    live.press(middle);
    live.until("the page alone", || !reader.get_chrome());
    live.rest();
    live.take("live", "manga-page-alone");
    live.drag(middle, width * 0.3, 0.0);
    live.until("the next page", || reads(abreast));
    if live.lies() {
        live.press(right);
        live.until("the first pages again", || reads(0));
    }
    live.press(left);
    live.until("the third page", || reads(2));
    keeps_its_page(&mut live, "pages");
    live.press(middle);
    live.until("the controls", || reader.get_chrome());
    live.rest();
    live.press_named("Reader settings");
    live.until("the settings", || reader.get_controls());
    live.wait(super::MOVEMENT);
    live.take("live", "manga-settings");
    live.press_named("Long strip");
    live.until("the strip", || loaded(reader.get_pages(), PAGES));
    live.press_named("Close");
    live.until("the settings to close", || !reader.get_controls());
    live.rest();
    live.drag(middle, 0.0, height * 0.4);
    live.drag(middle, 0.0, height * 0.4);
    live.drag(middle, 0.0, height * 0.4);
    live.until("an earlier page", || reader.get_page() < 2);
    live.rest();
    live.take("live", "manga-strip");
    keeps_its_page(&mut live, "strip");
}

fn keeps_its_page(live: &mut Live, look: &str) {
    let ui = live.ui.clone_strong();
    let reader = ui.global::<MangaReaderData>();
    let page = reader.get_page();

    for _ in 0..2 {
        live.lay_or_raise();
        live.rest();
        live.take("live", &format!("manga-{look}-turned"));

        assert_eq!(reader.get_page(), page, "{look}, {:?}", ui.window().size());
    }
}

#[test]
fn a_manga_chapter_is_saved_and_read_on_a_phone() {
    if runs_alone(ALONE, "a_manga_chapter_is_saved_and_read_on_a_phone") {
        reads_and_keeps(PHONE);
    }
}

#[test]
fn a_manga_chapter_is_saved_and_read_on_a_tablet() {
    if runs_alone(ALONE, "a_manga_chapter_is_saved_and_read_on_a_tablet") {
        reads_and_keeps(TABLET);
    }
}

#[test]
fn a_manga_chapter_is_saved_and_read_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_manga_chapter_is_saved_and_read_on_a_laid_tablet") {
        reads_and_keeps(LAID_TABLET);
    }
}
