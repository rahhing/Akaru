use std::time::Duration;

use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer};

use super::phone::{Phone, UPRIGHT};
use crate::{BackdropSpotlightData, HomeData, PageKind, Slide};

const TITLES: i32 = 5;
const A_REST: Duration = Duration::from_millis(80);
const LEFT_EDGE: (usize, usize) = (2, 300);
const MIDDLE: (usize, usize) = (195, 150);
const RIGHT_EDGE: (usize, usize) = (388, 300);
const LEFT: (f32, f32) = (60.0, 300.0);
const RIGHT: (f32, f32) = (330.0, 300.0);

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

fn seen(phone: &Phone) -> [Option<Cover>; 3] {
    [LEFT_EDGE, MIDDLE, RIGHT_EDGE].map(|place| Cover::at(phone, place))
}

#[test]
fn one_picture_fills_the_screen_and_the_next_comes_with_the_finger() {
    let phone = Phone::new(UPRIGHT);
    let home = phone.ui.global::<HomeData>();
    let spotlight = phone.ui.global::<BackdropSpotlightData>();
    let alone = [Some(Cover::Shown); 3];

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

        assert_eq!(seen(&phone), alone, "title {index}");
    }

    for (from, to, halfway) in [
        (RIGHT, LEFT, [Cover::Shown, Cover::Next, Cover::Next]),
        (
            LEFT,
            RIGHT,
            [Cover::Previous, Cover::Previous, Cover::Shown],
        ),
    ] {
        phone.press(from);
        phone.slide(from, to);

        assert_eq!(seen(&phone), halfway.map(Some), "from {from:?} to {to:?}");

        phone.slide(to, from);
        phone.wait(A_REST);
        phone.lift(from);
        phone.rest();

        assert_eq!(seen(&phone), alone, "back at {from:?}");
    }
}
