use std::cell::RefCell;

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont, point};
use akaru_ui::LABEL_FONT;
use i_slint_core::graphics::{ImageInner, SharedImageBuffer, euclid::Size2D};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, SharedString};

use crate::{AppWindow, GlowArt};

const KEPT: usize = 96;

const WORD: [Layer; 3] = [
    Layer::new(2.4, 0.58),
    Layer::new(6.2, 0.44),
    Layer::new(12.0, 0.32),
];

const SIGN: [Layer; 2] = [Layer::new(1.8, 0.6), Layer::new(6.0, 0.62)];

#[derive(Clone, Copy)]
struct Layer {
    spread: f32,
    strength: f32,
}

impl Layer {
    const fn new(spread: f32, strength: f32) -> Self {
        Self { spread, strength }
    }
}

struct Mask {
    width: usize,
    height: usize,
    light: Vec<f32>,
}

impl Mask {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            light: vec![0.0; width * height],
        }
    }

    fn add(&mut self, x: i32, y: i32, light: f32) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };

        if x < self.width && y < self.height {
            let spot = &mut self.light[y * self.width + x];

            *spot = (*spot + light).min(1.0);
        }
    }

    fn blurred(&self, spread: f32) -> Vec<f32> {
        let kernel = kernel(spread);
        let mut across = vec![0.0; self.light.len()];
        let mut down = vec![0.0; self.light.len()];

        for (from, to) in self
            .light
            .chunks_exact(self.width)
            .zip(across.chunks_exact_mut(self.width))
        {
            for (x, spot) in to.iter_mut().enumerate() {
                *spot = gathered(&kernel, x, self.width, |at| from[at]);
            }
        }

        for y in 0..self.height {
            for x in 0..self.width {
                down[y * self.width + x] =
                    gathered(&kernel, y, self.height, |at| across[at * self.width + x]);
            }
        }

        down
    }

    fn glowing(&self, layers: &[Layer], margin: usize) -> Image {
        let mut dark = vec![1.0_f32; self.light.len()];

        for layer in layers {
            for (dark, light) in dark.iter_mut().zip(self.blurred(layer.spread)) {
                *dark *= 1.0 - light * layer.strength;
            }
        }

        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(
            u32::try_from(self.width).unwrap_or_default(),
            u32::try_from(self.height).unwrap_or_default(),
        );

        for (at, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = (at % self.width, at / self.width);

            let inside = edge(x, self.width, margin) * edge(y, self.height, margin);
            let alpha = ((1.0 - dark[at]) * inside * 255.0).round() as u8;

            *pixel = Rgba8Pixel::new(255, 255, 255, alpha);
        }

        Image::from_rgba8(pixels)
    }
}

fn kernel(spread: f32) -> Vec<f32> {
    let reach = (spread * 3.0).ceil() as usize;
    let weights: Vec<f32> = (0..=reach)
        .map(|step| (-0.5 * (step as f32 / spread).powi(2)).exp())
        .collect();
    let total = weights[0] + 2.0 * weights[1..].iter().sum::<f32>();

    weights.into_iter().map(|weight| weight / total).collect()
}

fn gathered(kernel: &[f32], at: usize, length: usize, light: impl Fn(usize) -> f32) -> f32 {
    kernel
        .iter()
        .enumerate()
        .map(|(step, weight)| {
            let before = at.checked_sub(step).map_or(0.0, &light);
            let after = if step > 0 && at + step < length {
                light(at + step)
            } else {
                0.0
            };

            weight * (before + after)
        })
        .sum()
}

fn edge(at: usize, length: usize, margin: usize) -> f32 {
    let near = at.min(length - 1 - at) as f32 + 0.5;
    let share = (near / (margin as f32 * 0.6)).min(1.0);

    share * share * (3.0 - 2.0 * share)
}

fn word(font: &FontRef<'_>, text: &str, size: f32, margin: usize) -> Option<Image> {
    let units = font.units_per_em()?;
    let scale = PxScale::from(size * font.height_unscaled() / units);
    let scaled = font.as_scaled(scale);
    let mut glyphs: Vec<Glyph> = Vec::with_capacity(text.len());
    let mut end = 0.0;

    for letter in text.chars() {
        let glyph = scaled.glyph_id(letter);

        if let Some(last) = glyphs.last() {
            end += scaled.kern(last.id, glyph);
        }

        glyphs.push(glyph.with_scale_and_position(
            scale,
            point(margin as f32 + end, margin as f32 + scaled.ascent()),
        ));
        end += scaled.h_advance(glyph);
    }

    let mut mask = Mask::new(
        end.ceil() as usize + 2 * margin,
        scaled.height().ceil() as usize + 2 * margin,
    );

    for outline in glyphs
        .into_iter()
        .filter_map(|glyph| font.outline_glyph(glyph))
    {
        let corner = outline.px_bounds().min;

        outline.draw(|x, y, light| {
            mask.add(
                corner.x as i32 + x as i32,
                corner.y as i32 + y as i32,
                light,
            );
        });
    }

    Some(mask.glowing(&WORD, margin))
}

fn sign(source: &Image, size: f32, margin: usize) -> Option<Image> {
    let side = size.round() as u32;
    let inner: &ImageInner = source.into();

    let SharedImageBuffer::RGBA8Premultiplied(drawn) =
        inner.render_to_buffer(Some(Size2D::new(side, side)))?
    else {
        return None;
    };
    let (width, height) = (drawn.width() as usize, drawn.height() as usize);

    let mut mask = Mask::new(width + 2 * margin, height + 2 * margin);

    for (at, pixel) in drawn.as_slice().iter().enumerate() {
        let place = (at / width + margin) * mask.width + at % width + margin;

        mask.light[place] = f32::from(pixel.a) / 255.0;
    }

    Some(mask.glowing(&SIGN, margin))
}

struct Shelf<K>(RefCell<Vec<(K, u32, Image)>>);

impl<K: Clone + PartialEq> Shelf<K> {
    fn new() -> Self {
        Self(RefCell::new(Vec::new()))
    }

    fn take(&self, key: &K, size: f32, draw: impl FnOnce() -> Option<Image>) -> Image {
        let size = size.to_bits();
        let kept = self
            .0
            .borrow()
            .iter()
            .find(|(other, scale, _)| *scale == size && other == key)
            .map(|(_, _, image)| image.clone());

        if let Some(image) = kept {
            return image;
        }

        let image = draw().unwrap_or_default();
        let mut shelf = self.0.borrow_mut();

        if shelf.len() == KEPT {
            shelf.remove(0);
        }

        shelf.push((key.clone(), size, image.clone()));

        image
    }
}

pub fn connect(ui: &AppWindow) {
    let art = ui.global::<GlowArt>();
    let margin = art.get_margin() as usize;

    if let Ok(font) = FontRef::try_from_slice(LABEL_FONT) {
        let words = Shelf::<SharedString>::new();

        art.on_word(move |text, size| words.take(&text, size, || word(&font, &text, size, margin)));
    }

    let signs = Shelf::<Image>::new();

    art.on_sign(move |source, size| signs.take(&source, size, || sign(&source, size, margin)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: usize = 30;

    fn alphas(image: &Image) -> (usize, Vec<u8>) {
        let pixels = image.to_rgba8().unwrap();

        (
            pixels.width() as usize,
            pixels.as_slice().iter().map(|pixel| pixel.a).collect(),
        )
    }

    #[test]
    fn a_word_shines_at_its_letters_and_fades_to_nothing_at_the_border() {
        let font = FontRef::try_from_slice(LABEL_FONT).unwrap();

        let image = word(&font, "Schedule", 14.0, MARGIN).unwrap();
        let (width, alphas) = alphas(&image);

        let height = alphas.len() / width;
        let middle = &alphas[(height / 2) * width..][..width];

        let brightest = *middle.iter().max().unwrap();

        assert!((70..=200).contains(&brightest), "{brightest}");
        assert!(middle[MARGIN - 8] < brightest / 2);
        assert!(alphas[..width].iter().all(|alpha| *alpha <= 2));
        assert!(
            alphas
                .chunks(width)
                .all(|row| row[0] <= 2 && row[width - 1] <= 2)
        );
    }

    #[test]
    fn a_word_is_as_wide_as_its_letters_and_two_margins() {
        let font = FontRef::try_from_slice(LABEL_FONT).unwrap();

        let short = word(&font, "Home", 14.0, MARGIN).unwrap().size();
        let long = word(&font, "Libraries", 14.0, MARGIN).unwrap().size();

        assert_eq!(short.height, long.height);
        assert!((38..=46).contains(&(short.width as usize - 2 * MARGIN)));
        assert!(long.width > short.width);
    }

    #[test]
    fn a_glow_is_drawn_once_and_the_shelf_stays_small() {
        let shelf = Shelf::<usize>::new();
        let mut drawn = 0;

        for _ in 0..3 {
            shelf.take(&1, 14.0, || {
                drawn += 1;
                None
            });
        }
        for key in 0..200 {
            shelf.take(&key, 15.0, || None);
        }

        assert_eq!(drawn, 1);
        assert_eq!(shelf.0.borrow().len(), KEPT);
    }
}
