use std::collections::VecDeque;

use akaru_framing::{Room, Surface, compose, place};
use image::{
    RgbImage,
    imageops::{self, FilterType},
};
use parking_lot::Mutex;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::{AppWindow, BackdropFeatures, BackdropFrame, BackdropFraming, PictureFraming, framing};

const CAPACITY: usize = 16;
const SAMPLED: u32 = 64;
const ENLARGED: u32 = 6;
const AMBIENT_WIDTH: u32 = SAMPLED * ENLARGED;
const AMBIENT_BLUR: f32 = 2.4;
const SOFT_BLUR: f32 = 3.2;
const WIDE_ASPECT: f32 = 16.0 / 9.0;

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

#[derive(Clone)]
struct Features {
    ambient: Pixels,
    top_ambient: Pixels,
}

struct Recent<T>(VecDeque<(u64, T)>);

impl<T: Clone> Recent<T> {
    const fn new() -> Self {
        Self(VecDeque::new())
    }

    fn find(&mut self, key: u64) -> Option<T> {
        let index = self.0.iter().position(|(known, _)| *known == key)?;
        let entry = self.0.remove(index)?;
        let value = entry.1.clone();

        self.0.push_back(entry);
        Some(value)
    }

    fn keep(&mut self, key: u64, value: T) {
        if self.0.iter().any(|(known, _)| *known == key) {
            return;
        }

        if self.0.len() >= CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back((key, value));
    }
}

static AMBIENT: Mutex<Recent<Features>> = Mutex::new(Recent::new());
static SOFT: Mutex<Recent<Pixels>> = Mutex::new(Recent::new());
static WIDE: Mutex<Recent<Pixels>> = Mutex::new(Recent::new());

fn remembered<T: Clone>(
    recent: &Mutex<Recent<T>>,
    pixels: &Pixels,
    make: impl FnOnce(&Pixels) -> T,
) -> T {
    let key = framing::key(pixels);
    let known = recent.lock().find(key);

    known.unwrap_or_else(|| {
        let value = make(pixels);

        recent.lock().keep(key, value.clone());
        value
    })
}

fn sampled_height(pixels: &Pixels, most: u32) -> u32 {
    let height = SAMPLED as f32 * pixels.height() as f32 / pixels.width() as f32;

    height.round().clamp(8.0, most as f32) as u32
}

fn centre(place: u32, places: u32, size: u32) -> u32 {
    ((2 * u64::from(place) + 1) * u64::from(size) / (2 * u64::from(places))) as u32
}

fn blurred(pixels: &Pixels, height: u32, blur: f32) -> RgbImage {
    let (across, down) = (pixels.width(), pixels.height());
    let bytes = pixels.as_bytes();

    let small = RgbImage::from_fn(SAMPLED, height, |x, y| {
        let mut sum = [0u32; 3];

        for step in 0..4 {
            let left = centre(2 * x + step % 2, 2 * SAMPLED, across);
            let top = centre(2 * y + step / 2, 2 * height, down);

            let at = (top as usize * across as usize + left as usize) * 4;

            for (sum, shade) in sum.iter_mut().zip(&bytes[at..at + 3]) {
                *sum += u32::from(*shade) * u32::from(bytes[at + 3]);
            }
        }
        image::Rgb(sum.map(|value| ((value + 510) / 1020) as u8))
    });

    imageops::resize(
        &imageops::fast_blur(&small, blur),
        AMBIENT_WIDTH,
        height * ENLARGED,
        FilterType::Triangle,
    )
}

fn opaque(picture: &RgbImage) -> Pixels {
    let mut result = Pixels::new(picture.width(), picture.height());

    for (out, rgb) in result.make_mut_slice().iter_mut().zip(picture.pixels()) {
        *out = Rgba8Pixel::new(rgb[0], rgb[1], rgb[2], 255);
    }
    result
}

fn softened(pixels: &Pixels) -> Pixels {
    opaque(&blurred(
        pixels,
        sampled_height(pixels, 2 * SAMPLED),
        SOFT_BLUR,
    ))
}

fn widened(pixels: &Pixels) -> Pixels {
    let soft = blurred(pixels, sampled_height(pixels, 2 * SAMPLED), SOFT_BLUR);
    let height = ((soft.width() as f32 / WIDE_ASPECT).round() as u32).min(soft.height());
    let at = place(
        &framing::subject(pixels),
        soft.width() as f32 / soft.height() as f32,
        Room {
            aspect: WIDE_ASPECT,
            ..Room::default()
        },
    );

    let top = ((-at.y * height as f32).round() as u32).min(soft.height() - height);

    opaque(&imageops::crop_imm(&soft, 0, top, soft.width(), height).to_image())
}

fn smooth_alpha(t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
}

fn ambient_textures(pixels: &Pixels) -> (Pixels, Pixels) {
    let blurred = blurred(pixels, sampled_height(pixels, SAMPLED), AMBIENT_BLUR);
    let (w, h) = blurred.dimensions();

    let mut result = Pixels::new(w, h);

    let alpha = std::array::from_fn::<_, { AMBIENT_WIDTH as usize }, _>(|x| {
        let u = (x as f32 + 0.5) / w as f32;
        smooth_alpha(((0.50 - u) / 0.20).max((u - 0.84) / 0.08))
    });

    for ((out, rgb), a) in result
        .make_mut_slice()
        .iter_mut()
        .zip(blurred.pixels())
        .zip(alpha.iter().cycle())
    {
        *out = Rgba8Pixel::new(rgb[0], rgb[1], rgb[2], *a);
    }

    let top_height = 2 * h.div_ceil(10);
    let mut top = Pixels::new(w, top_height);

    for (y, (dst, src)) in top
        .make_mut_slice()
        .chunks_exact_mut(w as usize)
        .zip(blurred.rows())
        .enumerate()
    {
        let v = y as f32 / (top_height - 1) as f32;
        let alpha = smooth_alpha((1.0 - v) / 0.45);
        for (out, rgb) in dst.iter_mut().zip(src) {
            *out = Rgba8Pixel::new(rgb[0], rgb[1], rgb[2], alpha);
        }
    }
    (result, top)
}

fn features_of(pixels: &Pixels) -> Features {
    remembered(&AMBIENT, pixels, |pixels| {
        let (ambient, top_ambient) = ambient_textures(pixels);

        Features {
            ambient,
            top_ambient,
        }
    })
}

fn redrawn(
    image: &Image,
    recent: &Mutex<Recent<Pixels>>,
    draw: impl FnOnce(&Pixels) -> Pixels,
) -> Image {
    image
        .to_rgba8()
        .filter(|pixels| pixels.width() > 0 && pixels.height() > 0)
        .map(|pixels| Image::from_rgba8(remembered(recent, &pixels, draw)))
        .unwrap_or_default()
}

pub(crate) fn prewarm(pixels: &Pixels) {
    if pixels.width() > pixels.height() {
        features_of(pixels);
    }
}

fn source_features(image: &Image) -> Option<Features> {
    let size = image.size();

    if size.width <= size.height || size.height == 0 {
        return None;
    }
    image.to_rgba8().map(|pixels| features_of(&pixels))
}

fn artwork_accent(pixels: &Pixels) -> slint::Color {
    let mut best = [0u8; 3];
    let mut chroma = 0;

    for rgb in pixels.as_bytes().as_chunks::<4>().0.iter().step_by(157) {
        let [r, g, b] = [rgb[0], rgb[1], rgb[2]];

        let spread = r.max(g).max(b) - r.min(g).min(b);
        if spread > chroma {
            chroma = spread;
            best = [r, g, b];
        }
    }
    if chroma < 24 {
        return slint::Color::default();
    }

    let low = *best.iter().min().unwrap_or(&0);
    let [r, g, b] = best.map(|v| 144 + (u16::from(v - low) * 96 / u16::from(chroma)) as u8);
    slint::Color::from_rgb_u8(r, g, b)
}

fn features(image: Image) -> BackdropFeatures {
    let Some(map) = source_features(&image) else {
        return BackdropFeatures::default();
    };
    let size = image.size();
    BackdropFeatures {
        accent: artwork_accent(&map.ambient),
        aspect: size.width as f32 / size.height as f32,
        ambient: Image::from_rgba8(map.ambient),
        top_strip: Image::from_rgba8(map.top_ambient),
    }
}

fn frame(
    image: &Image,
    (width, height): (f32, f32),
    safe_top: f32,
    menu_end: f32,
) -> BackdropFrame {
    let size = image.size();
    let picture = size.width as f32 / size.height as f32;
    let aspect = width / height;

    if !(picture.is_finite() && picture > 1.0 && aspect.is_finite() && aspect > 0.0) {
        return BackdropFrame::default();
    }

    let Some(pixels) = image.to_rgba8() else {
        return BackdropFrame::default();
    };
    let at = compose(
        &framing::subject(&pixels),
        picture,
        Surface {
            aspect,
            bar: safe_top / height,
            menu: menu_end / width,
        },
    );

    BackdropFrame {
        x: at.x,
        y: at.y,
        width: at.width,
        height: at.height,
    }
}

pub(crate) fn bind(ui: &AppWindow) {
    ui.global::<BackdropFraming>().on_features(features);
    ui.global::<BackdropFraming>().on_cover_strip(|cover| {
        cover
            .to_rgba8()
            .filter(|pixels| pixels.width() > 0 && pixels.height() > 0)
            .map(|pixels| Image::from_rgba8(features_of(&pixels).top_ambient))
            .unwrap_or_default()
    });
    ui.global::<BackdropFraming>()
        .on_frame(|image, width, height, safe_top, menu_end| {
            frame(&image, (width, height), safe_top, menu_end)
        });
    ui.global::<PictureFraming>()
        .on_soften(|image| redrawn(&image, &SOFT, softened));
    ui.global::<PictureFraming>()
        .on_widen(|image| redrawn(&image, &WIDE, widened));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backdrop_keeps_its_shape_while_the_window_is_resized() {
        let art = Image::from_rgba8(Pixels::new(320, 180));

        for (width, menu) in [(360.0, 0.0), (640.0, 0.0), (288.0, 190.0), (944.0, 420.0)] {
            let at = frame(&art, (width, 180.0), 24.0, menu);

            assert!(at.width >= 0.6999 && at.height >= 0.9999, "{at:?}");
            assert!((at.width * width / (at.height * 180.0) - 16.0 / 9.0).abs() < 0.01);
        }
        for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(frame(&art, (width, 180.0), 0.0, 0.0).width, 0.0);
        }

        let cover = Image::from_rgba8(Pixels::new(180, 320));

        assert_eq!(frame(&cover, (640.0, 180.0), 0.0, 0.0).width, 0.0);
    }

    #[test]
    fn accent_rejects_neutrals_and_lifts_dark_colors() {
        let mut pixels = Pixels::new(1, 1);

        pixels.make_mut_slice()[0] = Rgba8Pixel::new(32, 32, 32, 255);

        assert_eq!(artwork_accent(&pixels).alpha(), 0);

        pixels.make_mut_slice()[0] = Rgba8Pixel::new(5, 5, 70, 255);

        let accent = artwork_accent(&pixels);

        assert_eq!(
            (accent.red(), accent.green(), accent.blue()),
            (144, 144, 240)
        );
    }

    #[test]
    fn ambient_edges_keep_spatial_color_and_a_clear_center() {
        let mut art = Pixels::new(320, 180);

        for (i, p) in art.make_mut_slice().iter_mut().enumerate() {
            *p = if i / 320 < 90 {
                Rgba8Pixel::new(225, 22, 3, 255)
            } else {
                Rgba8Pixel::new(3, 40, 190, 255)
            };
        }

        let (pixels, top) = ambient_textures(&art);

        assert_eq!((pixels.width(), pixels.height()), (384, 216));
        assert_eq!((top.width(), top.height()), (384, 44));

        let center = |y: usize| top.as_slice()[y * 384 + 192];

        assert!(center(0).r > 200);
        assert_eq!(center(22).a, 255);
        assert!((1..255).contains(&center(32).a));
        assert_eq!(center(43).a, 0);

        let p = |x: usize, y: usize| pixels.as_slice()[y * 6 * 384 + x * 6];

        assert!(p(0, 1).r > 200 && p(0, 34).b > 170);
        assert!(p(0, 18).r > 40 && p(0, 18).b > 40);
        assert_eq!(p(0, 8).a, 255);
        assert_eq!(p(63, 8).a, 255);
        assert_eq!(p(41, 8).a, 0);
        assert!((1..255).contains(&p(25, 8).a));
    }

    #[test]
    fn an_upright_cover_becomes_a_soft_picture_of_the_same_shape() {
        let mut cover = Pixels::new(200, 300);

        for (i, p) in cover.make_mut_slice().iter_mut().enumerate() {
            let shade = if (i / 200 / 10 + i % 200 / 10) % 2 == 0 {
                0
            } else {
                240
            };

            *p = Rgba8Pixel::new(shade, 40, 40, 255);
        }

        let soft = softened(&cover);
        let shades = soft.as_slice().iter().map(|p| p.r);
        let (least, most) = (shades.clone().min().unwrap(), shades.max().unwrap());

        assert_eq!((soft.width(), soft.height()), (384, 576));
        assert!(most - least < 90, "{least} to {most}");
        assert!(soft.as_slice().iter().all(|p| p.a == 255));
        assert_eq!(redrawn(&Image::default(), &SOFT, softened).size().width, 0);
    }

    #[test]
    fn a_cover_becomes_a_soft_wide_picture() {
        for (width, height) in [(200, 300), (200, 200), (320, 180), (400, 100)] {
            let wide = widened(&Pixels::new(width, height));

            assert_eq!(wide.width(), 384);
            assert!((96..=216).contains(&wide.height()), "{}", wide.height());
        }
    }

    #[test]
    fn the_least_used_picture_is_forgotten_first() {
        let mut recent = Recent::new();

        for key in 0..CAPACITY as u64 {
            recent.keep(key, key);
        }

        assert_eq!(recent.find(0), Some(0));

        recent.keep(100, 100);

        assert_eq!(recent.find(1), None);
        assert_eq!(recent.find(0), Some(0));
        assert_eq!(recent.find(100), Some(100));
    }

    #[test]
    fn tiny_ambient_image_cannot_leak_invisible_color() {
        let mut pixels = Pixels::new(2, 1);

        pixels.make_mut_slice().fill(Rgba8Pixel::new(255, 0, 0, 0));

        let (small, top) = ambient_textures(&pixels);

        assert!(top.as_slice().iter().all(|p| p.r == 0));
        assert!(small.as_slice().iter().all(|p| p.r == 0));
    }
}
