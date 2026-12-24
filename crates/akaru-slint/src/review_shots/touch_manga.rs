use std::{io::Cursor, time::Duration};

use akaru_testkit::{Request, Response, Server};
use axum::{Router, body::Bytes, http::Uri};
use i_slint_core::lengths::LogicalPoint;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};
use tokio::{net::TcpListener, task::JoinHandle};

use super::{
    Live, PHONE, TABLET, runs_alone,
    stream::add_extensions,
    track::{Changes, connect_anilist, first_entry, list_answer},
};
use crate::{DownloadPhase, MangaData, MangaReaderData, PageKind, navigation::Page};

const ALONE: &str = "manga";
const TITLE: &str = "Fixture Manga";
const PAGES: usize = 4;
const CHAPTERS: usize = 3;

const PROVIDER: &str = r#"
class Provider {
    getSettings() { return { supportsMultiLanguage: false, supportsMultiScanlator: false }; }
    search(options) { return [{ id: "manga", title: "Fixture Manga", year: 2024 }]; }
    findChapters(id) {
        return [1, 2, 3].map(number => ({
            id: id + "-" + number, url: "", title: "Chapter " + number + " - Tide " + number,
            chapter: String(number), index: number - 1
        }));
    }
    findChapterPages(id) {
        return [0, 1, 2, 3].map(index => ({ url: "PLACE" + id + "/" + index + ".jpg", index, headers: {} }));
    }
}"#;

struct Printer {
    base: String,
    task: JoinHandle<()>,
}

impl Printer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let sheets: Vec<Bytes> = (0..PAGES).map(sheet).collect();

        let router = Router::new().fallback(move |uri: Uri| async move {
            let index = uri.path().bytes().rev().nth(4).unwrap() - b'0';

            tokio::time::sleep(Duration::from_millis(1200)).await;
            sheets[usize::from(index)].clone()
        });
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        Self { base, task }
    }
}

fn sheet(index: usize) -> Bytes {
    let ink = Rgb([24, 24, 28]);
    let paper = Rgb([236, 234, 228]);
    let shade = Rgb([150 - 20 * index as u8, 156, 170]);
    let mut bytes = Cursor::new(Vec::new());

    let page = RgbImage::from_fn(720, 1080, |x, y| {
        let (column, row) = (x % 360, y % 360);

        if column < 14 || row < 14 || x > 706 || y > 1066 {
            paper
        } else if column < 18 || row < 18 || column > 355 || row > 355 {
            ink
        } else if (x / 360 + y / 360 + index as u32).is_multiple_of(2) {
            shade
        } else {
            Rgb([210, 208, 202])
        }
    });

    DynamicImage::ImageRgb8(page)
        .write_to(&mut bytes, ImageFormat::Jpeg)
        .unwrap();
    bytes.into_inner().into()
}

fn media() -> Value {
    json!({
        "id": 1, "idMal": null, "type": "MANGA", "format": "MANGA", "status": "FINISHED",
        "title": {"romaji": TITLE, "english": TITLE, "native": null, "userPreferred": TITLE},
        "description": "A made-up manga for a test.", "episodes": null, "duration": null,
        "chapters": CHAPTERS, "volumes": 1, "genres": ["Drama"], "season": null,
        "seasonYear": null, "startDate": {"year": 2024, "month": 1, "day": 2},
        "weightedScore": 80, "popularity": 10, "isAdult": false, "isFavourite": false,
        "nextAiringEpisode": null, "coverImage": null, "bannerImage": null, "synonyms": [],
        "studios": {"nodes": [], "edges": []}, "trailer": null, "rankings": [],
        "relations": {"edges": []}, "characters": {"edges": []},
    })
}

fn anilist_answer(request: &Request, entry: &mut Value, changes: &Changes) -> Response {
    let answer = match request.json()["operationName"].as_str().unwrap_or_default() {
        "MangaCollection" => json!({"data": {"MediaListCollection": {
            "hasNextChunk": false,
            "lists": [{"name": "Reading", "isCustomList": false, "entries": [entry]}],
        }}}),
        "AnimeCollection" => json!({"data": {"MediaListCollection": {
            "hasNextChunk": false, "lists": [],
        }}}),
        "TitleInfoById" => json!({"data": {"Media": media()}}),
        "TrendingMangaQuery" => json!({"data": {"Page": {"media": [media()]}}}),
        _ => return list_answer(request, entry, changes),
    };

    Response::new(200, answer.to_string())
}

fn shelf_answer(request: &Request, pictures: &str) -> Response {
    let manifest = json!({
        "id": "harbour-manga", "name": "Harbour Manga", "version": "1.0.0",
        "language": "javascript", "type": "manga-provider", "payloadURI": "manga.js",
    });

    match request.target.as_str() {
        "/manga.json" => Response::new(200, manifest.to_string()),
        "/manga.js" => Response::new(200, PROVIDER.replace("PLACE", pictures)),
        _ => Response::new(404, "{}"),
    }
}

fn reads_and_keeps(size: PhysicalSize) {
    let live = Live::new(size);
    let manga = live.ui.global::<MangaData>();
    let reader = live.ui.global::<MangaReaderData>();
    let changes = Changes::default();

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

    let (list, shelf, printer) = live.session.runtime.block_on(async {
        let mut entry = first_entry();
        let saved = changes.clone();
        let printer = Printer::start().await;
        let pictures = printer.base.clone();

        entry["media"] = media();

        let list = Server::start(move |request| anilist_answer(request, &mut entry, &saved)).await;
        let shelf = Server::start(move |request| shelf_answer(request, &pictures)).await;

        live.app.read_pages_nearby().await.unwrap();

        (list, shelf, printer)
    });

    live.app
        .tracking()
        .unwrap()
        .keep_anilist_at(list.base.clone())
        .unwrap();
    add_extensions(&live, &shelf.base, &["manga"]);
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
    printer.task.abort();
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
