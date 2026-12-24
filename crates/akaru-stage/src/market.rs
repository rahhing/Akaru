use axum::body::Bytes;
use image::Rgb;
use serde_json::{Value, json};

use crate::{
    Service, StageError,
    hall::{Answer, Asked, Hall},
    props::picture,
    words::{NOVEL_LINES, NOVELS, PAGES},
};

const NOVEL_SCRIPT: &str = include_str!("market/novels.js");
const STREAM_SCRIPT: &str = include_str!("market/streams.js");
const RELEASE_SCRIPT: &str = include_str!("market/releases.js");
const MANGA_SCRIPT: &str = include_str!("market/manga.js");

struct Offer {
    file: &'static str,
    name: &'static str,
    kind: &'static str,
}

const OFFERS: [Offer; 4] = [
    Offer {
        file: "lantern",
        name: NOVELS,
        kind: "novel-provider",
    },
    Offer {
        file: "streams",
        name: "Harbour Streams",
        kind: "onlinestream-provider",
    },
    Offer {
        file: "releases",
        name: "Harbour Releases",
        kind: "anime-torrent-provider",
    },
    Offer {
        file: "manga",
        name: "Harbour Manga",
        kind: "manga-provider",
    },
];

impl Offer {
    fn manifest(&self) -> Value {
        let place = |ending: &str| format!("{}/{}.{ending}", Service::Market.address(), self.file);

        json!({
            "id": self.file, "name": self.name, "version": "1.0.0", "language": "javascript",
            "type": self.kind, "novelKind": "web-novel",
            "description": "Made up for a test.", "manifestURI": place("json"),
            "payloadURI": place("js"),
        })
    }
}

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    let parts = asked.parts();
    let [file] = parts.as_slice() else {
        return Answer::Unknown;
    };

    if *file == "all.json" {
        return Answer::Json(OFFERS.iter().map(Offer::manifest).collect());
    }

    match file.split_once('.') {
        Some((name, "json")) => OFFERS
            .iter()
            .find(|offer| offer.file == name)
            .map_or(Answer::Unknown, |offer| Answer::Json(offer.manifest())),
        Some((name, "js")) => script(hall, name).map_or(Answer::Unknown, Answer::Text),
        _ => Answer::Unknown,
    }
}

fn script(hall: &Hall, name: &str) -> Option<String> {
    let clip = format!("{}/clip.mkv", Service::Files.address());
    let lines: String = NOVEL_LINES
        .iter()
        .map(|line| format!("<p>{line}</p>"))
        .collect();

    Some(match name {
        "lantern" => NOVEL_SCRIPT.replace("LINES", &lines),
        "streams" => STREAM_SCRIPT.replace("PLACE", &clip),
        "manga" => MANGA_SCRIPT.replace("PLACE", &format!("{}/", Service::Pages.address())),
        "releases" => {
            let release = hall.release.get()?;

            RELEASE_SCRIPT
                .replace("HASH", &release.hash)
                .replace("PLACE", &release.magnet)
        }
        _ => return None,
    })
}

pub(crate) fn page(hall: &Hall, asked: &Asked) -> Answer {
    asked
        .parts()
        .last()
        .and_then(|file| file.split_once('.'))
        .and_then(|(index, _)| index.parse::<usize>().ok())
        .and_then(|index| hall.pages.get(index))
        .map_or(Answer::Unknown, |page| Answer::picture(page.clone()))
}

pub(crate) fn draw_pages() -> Result<Vec<Bytes>, StageError> {
    (0..PAGES).map(draw_page).collect()
}

fn draw_page(index: usize) -> Result<Bytes, StageError> {
    let ink = Rgb([24, 24, 28]);
    let paper = Rgb([236, 234, 228]);
    let shade = Rgb([150 - 20 * index as u8, 156, 170]);

    picture(720, 1080, |x, y| {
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
    })
}
