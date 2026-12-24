use akaru_stage::{
    Service,
    words::{CHAPTERS, PAGES},
};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{Live, PHONE, TABLET, runs_alone, stream::add_extensions, track::connect_anilist};
use crate::{DownloadPhase, MangaData, MangaReaderData, PageKind, navigation::Page};

const ALONE: &str = "manga";

fn reads_and_keeps(size: PhysicalSize) {
    let live = Live::new(size);
    let manga = live.ui.global::<MangaData>();
    let reader = live.ui.global::<MangaReaderData>();
    let middle = LogicalPoint::new(size.width as f32 * 0.7, size.height as f32 * 0.5);
    let saved = || {
        manga
            .get_chapter_rows()
            .iter()
            .find(|row| row.transfer.phase == DownloadPhase::Done)
            .map(|row| row.name.to_string())
    };

    let loaded = || {
        let pages = reader.get_pages();

        live.ui.get_page() == PageKind::MangaReader
            && pages.row_count() == PAGES
            && pages.iter().next().is_some_and(|page| page.loaded)
    };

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
    live.until("the first page", loaded);
    live.rest();
    live.take("live", "manga-page");
    live.drag(middle, 0.0, -380.0);
    live.drag(middle, 0.0, -380.0);
    live.drag(middle, 0.0, -380.0);
    live.drag(middle, 0.0, -380.0);
    live.until("the second page", || reader.get_page() > 0);
    live.rest();
    live.take("live", "manga-second-page");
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
