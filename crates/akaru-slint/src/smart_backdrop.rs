//! Process-local composition features and tiny blurred edge textures.
//! The cache never holds the full source image, its path, or its URL.
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Mutex,
};

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::{AppWindow, BackdropFrame, BackdropFraming, backdrop_analysis, backdrop_geometry};

// About 5 MiB for sixteen 16:9 backdrops (at most 9 MiB total).
const CAPACITY: usize = 16;
const AMBIENT_SAMPLE_WIDTH: u32 = 64;
const AMBIENT_WIDTH: u32 = 384;
type Map = [f32; 24];
type Pixels = SharedPixelBuffer<Rgba8Pixel>;

#[derive(Clone)]
struct Features {
    detail: Map,
    ambient: Pixels,
}

static MAPS: Mutex<VecDeque<(u64, Features)>> = Mutex::new(VecDeque::new());

fn signature(pixels: &Pixels) -> u64 {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let bytes = pixels.as_bytes();
    let mut hash = DefaultHasher::new();
    (width, height).hash(&mut hash);
    for row in 0..8 {
        let y = (2 * row + 1) * height / 16;
        // The ambient layer extends the sides; otherwise-identical banners
        // with different edge colors should not share a cached blur.
        for x in [0, width - 1] {
            let start = 4 * (y * width + x);
            bytes[start..start + 4].hash(&mut hash);
        }
        for column in 0..12 {
            let x = (2 * column + 1) * width / 24;
            // Shift alternating rows so repeated stripes do not alias as easily.
            let x = (x + (row % 2) * (width / 48)).min(width - 1);
            let start = 4 * (y * width + x);
            bytes[start..start + 4].hash(&mut hash);
        }
    }
    hash.finish()
}

// The shared surface paints this over the sharp art, stretched to the
// viewport. Bake the feather into the thumbnail so the center stays fully
// sharp and there is no per-frame mask, GPU blur or full-size allocation.
fn ambient_texture(pixels: &Pixels) -> Pixels {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let w = AMBIENT_SAMPLE_WIDTH;
    let h = (w as f32 * height as f32 / width as f32)
        .round()
        .clamp(8.0, w as f32) as u32;
    let bytes = pixels.as_bytes();
    // Four stratified samples per texel, compositing transparent pixels
    // over black before filtering to prevent hidden RGB leaking into the blur.
    let small = image::RgbImage::from_fn(w, h, |x, y| {
        let mut sum = [0u32; 3];
        for dy in [1, 3] {
            let sy = (4 * y as usize + dy) * height / (4 * h as usize);
            for dx in [1, 3] {
                let sx = (4 * x as usize + dx) * width / (4 * w as usize);
                let i = (sy * width + sx) * 4;
                for c in 0..3 {
                    sum[c] += u32::from(bytes[i + c]) * u32::from(bytes[i + 3]);
                }
            }
        }
        image::Rgb(sum.map(|value| ((value + 510) / 1020) as u8))
    });
    let blurred = image::imageops::fast_blur(&small, 2.4);
    // The software renderer samples clipped images discretely. Interpolate
    // this small texture once rather than showing the coarse sampling grid.
    let scale = AMBIENT_WIDTH / AMBIENT_SAMPLE_WIDTH;
    let (w, h) = (w * scale, h * scale);
    let blurred = image::imageops::resize(&blurred, w, h, image::imageops::FilterType::Triangle);
    let mut result = Pixels::new(w, h);

    // Fitted images leave at most 26% on the left and 6% on the right.
    // Use a smooth shoulder inside the sharp image to hide both joins.
    let alpha = std::array::from_fn::<_, { AMBIENT_WIDTH as usize }, _>(|x| {
        let u = (x as f32 + 0.5) / w as f32;
        let t = ((0.50 - u) / 0.20).max((u - 0.84) / 0.08).clamp(0.0, 1.0);
        (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
    });
    for ((out, rgb), a) in result
        .make_mut_slice()
        .iter_mut()
        .zip(blurred.pixels())
        .zip(alpha.iter().cycle())
    {
        *out = Rgba8Pixel::new(rgb[0], rgb[1], rgb[2], *a);
    }
    result
}

fn interest(pixels: &Pixels) -> Features {
    let (width, height) = (pixels.width(), pixels.height());
    if width == 0 || height == 0 {
        return Features {
            detail: [0.0; 24],
            ambient: Pixels::new(0, 0),
        };
    }
    let key = signature(pixels);
    if let Ok(mut cache) = MAPS.lock()
        && let Some(index) = cache.iter().position(|(id, _)| *id == key)
        && let Some(entry) = cache.remove(index)
    {
        let features = entry.1.clone();
        cache.push_back(entry);
        return features;
    }

    let bytes = pixels.as_bytes();
    let detail = backdrop_analysis::analyze_rgba(width, height, |x, y| {
        let n = 4 * (y as usize * width as usize + x as usize);
        [bytes[n], bytes[n + 1], bytes[n + 2], bytes[n + 3]]
    });
    let map = Features {
        detail,
        ambient: ambient_texture(pixels),
    };
    if let Ok(mut cache) = MAPS.lock()
        && !cache.iter().any(|(id, _)| *id == key)
    {
        if cache.len() >= CAPACITY {
            cache.pop_front();
        }
        cache.push_back((key, map.clone()));
    }
    map
}

pub(crate) fn prewarm(pixels: &Pixels) {
    if pixels.width() > pixels.height() {
        let _ = interest(pixels);
    }
}

// Source-only binding: Slint reuses this image when the window resizes.
// Unlike smart cropping, this also applies to path-backed demo artwork and
// near-native aspect ratios. Read the existing Slint image, never reopen it.
fn ambient(image: Image) -> Image {
    let size = image.size();
    if size.width <= size.height || size.height == 0 {
        return Image::default();
    }
    image
        .to_rgba8()
        .map(|pixels| Image::from_rgba8(interest(&pixels).ambient))
        .unwrap_or_default()
}

fn frame(image: Image, width: f32, height: f32) -> BackdropFrame {
    let size = image.size();
    if size.width <= size.height
        || size.height == 0
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
        || image.path().is_some()
    {
        return BackdropFrame::default();
    }
    let art_aspect = size.width as f32 / size.height as f32;
    let surface_aspect = width / height;
    // Keep the old fast path for near-native or tall surfaces. The smart
    // path is for ultra-wide backdrop slots that would cut into the artwork.
    if surface_aspect / art_aspect < 1.24 {
        return BackdropFrame::default();
    }
    let Some(pixels) = image.to_rgba8() else {
        return BackdropFrame::default();
    };
    let map = interest(&pixels);
    if map.detail.iter().all(|&weight| weight == 0.0) {
        return BackdropFrame::default();
    }
    let crop = backdrop_geometry::compose(&map.detail, art_aspect, surface_aspect);
    BackdropFrame {
        x: crop.x,
        y: crop.y,
        width: crop.width,
        height: crop.height,
    }
}

pub(crate) fn bind(ui: &AppWindow) {
    ui.global::<BackdropFraming>().on_frame(frame);
    ui.global::<BackdropFraming>().on_ambient(ambient);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let pixels = ambient_texture(&art);
        assert_eq!((pixels.width(), pixels.height()), (384, 216));
        let p = |x: usize, y: usize| pixels.as_slice()[y * 6 * 384 + x * 6];
        assert!(p(0, 1).r > 200 && p(0, 34).b > 170);
        assert!(p(0, 18).r > 40 && p(0, 18).b > 40);
        assert_eq!(p(0, 8).a, 255);
        assert_eq!(p(63, 8).a, 255);
        assert_eq!(p(41, 8).a, 0);
        assert!((1..255).contains(&p(25, 8).a));
    }

    #[test]
    fn tiny_ambient_image_cannot_leak_invisible_color() {
        let mut pixels = Pixels::new(2, 1);
        pixels.make_mut_slice().fill(Rgba8Pixel::new(255, 0, 0, 0));
        let small = ambient_texture(&pixels);
        assert!(small.as_slice().iter().all(|p| p.r == 0));
    }
}
