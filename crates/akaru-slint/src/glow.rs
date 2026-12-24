use std::{cell::RefCell, ops::Range};

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont, point};
use akaru_ui::LABEL_FONT;
use i_slint_core::graphics::{ImageInner, SharedImageBuffer, euclid::Size2D};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, SharedString};

use crate::{AppWindow, GlowArt};

const KEPT: usize = 128;
const COARSE_FROM: f32 = 4.0;
const ELLIPSIS: char = '…';
const BLOCK_LIGHT: f32 = 0.5;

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

    fn fill(&mut self, across: Range<usize>, down: Range<usize>, light: f32) {
        for y in down {
            for x in across.clone() {
                self.add(x as i32, y as i32, light);
            }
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
            add_scaled(to, from, kernel[0]);
            for (step, weight) in kernel.iter().enumerate().take(self.width).skip(1) {
                add_scaled(&mut to[step..], from, *weight);
                add_scaled(to, &from[step..], *weight);
            }
        }

        for (y, to) in down.chunks_exact_mut(self.width).enumerate() {
            let row = |y: usize| &across[y * self.width..][..self.width];

            add_scaled(to, row(y), kernel[0]);
            for (step, weight) in kernel.iter().enumerate().skip(1) {
                if step <= y {
                    add_scaled(to, row(y - step), *weight);
                }
                if y + step < self.height {
                    add_scaled(to, row(y + step), *weight);
                }
            }
        }

        down
    }

    fn halved(&self) -> Self {
        let mut half = Self::new(self.width.div_ceil(2), self.height.div_ceil(2));

        for (at, light) in self.light.iter().enumerate() {
            let (x, y) = (at % self.width, at / self.width);

            half.light[y / 2 * half.width + x / 2] += light * 0.25;
        }

        half
    }

    fn softened(&self, coarse: &Self, spread: f32) -> Vec<f32> {
        if spread < COARSE_FROM {
            return self.blurred(spread);
        }

        let soft = coarse.blurred(spread / 2.0);
        let spot = |x: usize, y: usize| {
            soft[y.min(coarse.height - 1) * coarse.width + x.min(coarse.width - 1)]
        };

        (0..self.light.len())
            .map(|at| {
                let (x, y) = (at % self.width, at / self.width);
                let (column, beside) = (x / 2, neighbour(x));
                let (row, below) = (y / 2, neighbour(y));

                spot(column, row) * 0.5625
                    + (spot(beside, row) + spot(column, below)) * 0.1875
                    + spot(beside, below) * 0.0625
            })
            .collect()
    }

    fn glowing(&self, layers: &[Layer], margin: usize) -> Image {
        let coarse = self.halved();
        let mut dark = vec![1.0_f32; self.light.len()];

        for layer in layers {
            for (dark, light) in dark.iter_mut().zip(self.softened(&coarse, layer.spread)) {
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

fn add_scaled(to: &mut [f32], from: &[f32], weight: f32) {
    for (to, from) in to.iter_mut().zip(from) {
        *to += from * weight;
    }
}

fn neighbour(at: usize) -> usize {
    if at % 2 == 0 {
        (at / 2).saturating_sub(1)
    } else {
        at / 2 + 1
    }
}

fn edge(at: usize, length: usize, margin: usize) -> f32 {
    let near = at.min(length - 1 - at) as f32 + 0.5;
    let share = (near / (margin as f32 * 0.6)).min(1.0);

    share * share * (3.0 - 2.0 * share)
}

struct Line {
    glyphs: Vec<Glyph>,
    blocks: Vec<f32>,
    end: f32,
}

fn letters(font: &FontRef<'_>, text: &str, size: f32, scale: PxScale, room: f32) -> Line {
    let scaled = font.as_scaled(scale);
    let dots = scaled.h_advance(scaled.glyph_id(ELLIPSIS));

    let mut line = Line {
        glyphs: Vec::with_capacity(text.len()),
        blocks: Vec::new(),
        end: 0.0,
    };

    for letter in text.chars() {
        let glyph = scaled.glyph_id(letter);
        let missing = glyph.0 == 0;

        let kern = line
            .glyphs
            .last()
            .map_or(0.0, |last| scaled.kern(last.id, glyph));
        let advance = if missing {
            size
        } else {
            scaled.h_advance(glyph)
        };

        if room > 0.0 && line.end + kern + advance + dots > room {
            line.glyphs.push(
                scaled
                    .glyph_id(ELLIPSIS)
                    .with_scale_and_position(scale, point(line.end, 0.0)),
            );
            line.end += dots;
            break;
        }

        line.end += kern;
        if missing {
            line.blocks.push(line.end);
        } else {
            line.glyphs
                .push(glyph.with_scale_and_position(scale, point(line.end, 0.0)));
        }
        line.end += advance;
    }

    line
}

fn word(font: &FontRef<'_>, text: &str, size: f32, room: f32, margin: usize) -> Option<Image> {
    let units = font.units_per_em()?;
    let scale = PxScale::from(size * font.height_unscaled() / units);
    let scaled = font.as_scaled(scale);
    let line = letters(font, text, size, scale, room);

    let mut mask = Mask::new(
        line.end.ceil() as usize + 2 * margin,
        scaled.height().ceil() as usize + 2 * margin,
    );
    let baseline = margin as f32 + scaled.ascent();

    for start in line.blocks {
        let left = margin as f32 + start;

        mask.fill(
            (left + 0.1 * size) as usize..(left + 0.9 * size) as usize,
            (baseline - 0.78 * size) as usize..(baseline + 0.06 * size) as usize,
            BLOCK_LIGHT,
        );
    }

    for outline in line
        .glyphs
        .into_iter()
        .filter_map(|glyph| font.outline_glyph(glyph))
    {
        let corner = outline.px_bounds().min + point(margin as f32, baseline);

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

struct Shelf<K>(RefCell<Vec<(K, [u32; 2], Image)>>);

impl<K: Clone + PartialEq> Shelf<K> {
    fn new() -> Self {
        Self(RefCell::new(Vec::new()))
    }

    fn take(&self, key: &K, size: [f32; 2], draw: impl FnOnce() -> Option<Image>) -> Image {
        let size = size.map(f32::to_bits);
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

        art.on_word(move |text, size, room| {
            words.take(&text, [size, room], || {
                word(&font, &text, size, room, margin)
            })
        });
    }

    let signs = Shelf::<Image>::new();

    art.on_sign(move |source, size| {
        signs.take(&source, [size, 0.0], || sign(&source, size, margin))
    });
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

        let image = word(&font, "Schedule", 14.0, 0.0, MARGIN).unwrap();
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

        let short = word(&font, "Home", 14.0, 0.0, MARGIN).unwrap().size();
        let long = word(&font, "Libraries", 14.0, 0.0, MARGIN).unwrap().size();

        assert_eq!(short.height, long.height);
        assert!((38..=46).contains(&(short.width as usize - 2 * MARGIN)));
        assert!(long.width > short.width);
    }

    #[test]
    fn a_shortened_word_glows_as_far_as_its_dots() {
        let font = FontRef::try_from_slice(LABEL_FONT).unwrap();
        let title = "The Irregular at Magic High School: Visitor Arc";

        let whole = word(&font, title, 15.0, 0.0, MARGIN).unwrap().size();
        let short = word(&font, title, 15.0, 180.0, MARGIN).unwrap().size();
        let fits = word(&font, "Overlord", 15.0, 180.0, MARGIN).unwrap().size();

        assert!(whole.width - 60 > 330);
        assert!((160..=181).contains(&(short.width - 60)));
        assert!((60..=72).contains(&(fits.width - 60)));
    }

    #[test]
    fn letters_the_font_lacks_glow_as_soft_blocks_of_their_width() {
        let font = FontRef::try_from_slice(LABEL_FONT).unwrap();

        let image = word(&font, "転生したら", 16.0, 0.0, MARGIN).unwrap();
        let (width, alphas) = alphas(&image);

        let height = alphas.len() / width;
        let middle = &alphas[(height / 2) * width..][..width];

        assert_eq!(width, 5 * 16 + 2 * MARGIN);
        assert!(middle[MARGIN + 8] > 60 && middle[MARGIN + 72] > 60);
    }

    #[test]
    fn the_coarse_blur_matches_the_exact_one() {
        let mut mask = Mask::new(121, 77);

        mask.fill(40..62, 30..41, 1.0);
        mask.fill(66..70, 28..44, 0.8);

        let exact = mask.blurred(6.2);
        let soft = mask.softened(&mask.halved(), 6.2);

        let furthest = exact
            .iter()
            .zip(&soft)
            .map(|(exact, soft)| (exact - soft).abs())
            .fold(0.0, f32::max);

        assert!(furthest < 0.012, "{furthest}");
    }

    #[test]
    fn a_glow_is_drawn_once_and_the_shelf_stays_small() {
        let shelf = Shelf::<usize>::new();
        let mut drawn = 0;

        for _ in 0..3 {
            shelf.take(&1, [14.0, 0.0], || {
                drawn += 1;
                None
            });
        }
        for key in 0..200 {
            shelf.take(&key, [15.0, 0.0], || None);
        }

        assert_eq!(drawn, 1);
        assert_eq!(shelf.0.borrow().len(), KEPT);
    }
}
