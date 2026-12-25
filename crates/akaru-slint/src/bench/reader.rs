use std::str::FromStr;

use akaru_app::BookSettings;
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use crate::{
    AppWindow, BookParagraphData, BookReaderData, MangaImage, MangaReaderData, PageKind,
    pages::book_reader::set_book_appearance,
};

const PARAGRAPHS: usize = 300;
const SHORTEST: usize = 6;
const LONGEST: usize = 70;
const WORDS: [&str; 12] = [
    "harbor", "the", "lantern", "of", "a", "quiet", "tide", "and", "islands", "under", "paper",
    "sails",
];
const PICTURES: usize = 24;
const PICTURE_WIDTH: u32 = 1080;
const PICTURE_HEIGHT: u32 = 1620;
const STRIP: i32 = 0;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} is not a reader; use novel or strip")]
pub struct UnknownReader(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    Novel,
    Strip,
}

impl FromStr for Reader {
    type Err = UnknownReader;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "novel" => Ok(Self::Novel),
            "strip" => Ok(Self::Strip),
            _ => Err(UnknownReader(name.to_owned())),
        }
    }
}

impl Reader {
    pub fn open(self, ui: &AppWindow) {
        match self {
            Self::Novel => {
                let book = ui.global::<BookReaderData>();

                set_book_appearance(&book, BookSettings::default());
                book.set_scroll(true);
                book.set_blocks(ModelRc::new(VecModel::from_iter(
                    (0..PARAGRAPHS).map(paragraph),
                )));
                ui.set_page(PageKind::BookReader);
            }
            Self::Strip => {
                let manga = ui.global::<MangaReaderData>();
                let pages: Vec<_> = (0..PICTURES).map(picture).collect();

                manga.set_mode(STRIP);
                manga.set_zoom(1.0);
                manga.set_page_count(PICTURES as i32);
                manga.set_strip_length(pages.iter().map(|page| page.strip_height).sum());
                manga.set_pages(ModelRc::new(VecModel::from(pages)));
                ui.set_page(PageKind::MangaReader);
            }
        }
    }
}

fn paragraph(index: usize) -> BookParagraphData {
    let length = SHORTEST + index * 37 % (LONGEST - SHORTEST);
    let words: Vec<_> = (0..length)
        .map(|word| WORDS[(index * 7 + word * 5) % WORDS.len()])
        .collect();

    BookParagraphData {
        text: words.join(" ").into(),
        ..Default::default()
    }
}

fn picture(index: usize) -> MangaImage {
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(PICTURE_WIDTH, PICTURE_HEIGHT);
    let height = PICTURE_HEIGHT as f32 / PICTURE_WIDTH as f32;
    let rows = pixels.make_mut_slice().chunks_mut(PICTURE_WIDTH as usize);

    for (y, row) in rows.enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let shade = ((x / 9 + y / 7 + index * 40) % 256) as u8;

            *pixel = Rgb8Pixel::new(shade, shade, shade);
        }
    }

    MangaImage {
        artwork: Image::from_rgb8(pixels),
        loaded: true,
        width_ratio: height.recip(),
        strip_offset: index as f32 * height,
        strip_height: height,
        ..Default::default()
    }
}
