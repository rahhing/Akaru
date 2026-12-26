use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer};

use super::phone::{Phone, UPRIGHT};
use crate::{BackdropSpotlightData, HomeData, PageKind, Slide};

const TITLES: i32 = 5;
const LEFT_EDGE: (usize, usize) = (2, 300);
const MIDDLE: (usize, usize) = (195, 150);
const RIGHT_EDGE: (usize, usize) = (388, 300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cover {
    Previous,
    Shown,
    Next,
}

impl Cover {
    fn picture(self) -> Image {
        let mut pixels = SharedPixelBuffer::new(200, 300);

        pixels.make_mut_slice().fill(match self {
            Self::Previous => Rgb8Pixel::new(200, 0, 0),
            Self::Shown => Rgb8Pixel::new(0, 200, 0),
            Self::Next => Rgb8Pixel::new(0, 0, 200),
        });
        Image::from_rgb8(pixels)
    }

    fn at(phone: &Phone, place: (usize, usize)) -> Option<Self> {
        let pixel = phone.pixel(place);

        match (pixel.r > 40, pixel.g > 40, pixel.b > 40) {
            (true, false, false) => Some(Self::Previous),
            (false, true, false) => Some(Self::Shown),
            (false, false, true) => Some(Self::Next),
            _ => None,
        }
    }
}

#[test]
fn the_deck_shows_every_cover_in_its_place_after_each_turn() {
    let phone = Phone::new(UPRIGHT);
    let home = phone.ui.global::<HomeData>();
    let spotlight = phone.ui.global::<BackdropSpotlightData>();

    home.set_backdrop_enabled(true);
    home.set_before(Slide {
        cover: Cover::Previous.picture(),
        ..Default::default()
    });
    home.set_after(Slide {
        cover: Cover::Next.picture(),
        ..Default::default()
    });
    spotlight.set_item(Slide {
        id: 1,
        title: "Glass Harbor".into(),
        cover: Cover::Shown.picture(),
        ..Default::default()
    });
    spotlight.set_count(TITLES);
    phone.ui.set_page(PageKind::Home);

    for index in (0..TITLES).chain((0..TITLES).rev()) {
        spotlight.set_index(index);
        phone.rest();

        assert_eq!(
            [LEFT_EDGE, MIDDLE, RIGHT_EDGE].map(|place| Cover::at(&phone, place)),
            [Cover::Previous, Cover::Shown, Cover::Next].map(Some),
            "title {index}"
        );
    }
}
