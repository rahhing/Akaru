//! Process-local composition features and tiny blurred edge textures.
//! The cache never holds the full source image, its path, or its URL.
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Mutex,
};

use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer};

use crate::{
    AppWindow, BackdropFeatures, BackdropFrame, BackdropFraming, backdrop_analysis,
    backdrop_geometry,
};

// About 6 MiB for sixteen 16:9 backdrops (under 11 MiB of pixels total).
const CAPACITY: usize = 16;
const AMBIENT_SAMPLE_WIDTH: u32 = 64;
const AMBIENT_WIDTH: u32 = 384;
type Map = [f32; 24];
type Pixels = SharedPixelBuffer<Rgba8Pixel>;

#[derive(Clone)]
struct Features {
    detail: Map,
    ambient: Pixels,
    top_ambient: Pixels,
}

static MAPS: Mutex<VecDeque<(u64, Features)>> = Mutex::new(VecDeque::new());

fn ambient_sample_height(width: u32, height: u32) -> u32 {
    let w = AMBIENT_SAMPLE_WIDTH;
    (w as f32 * height as f32 / width as f32)
        .round()
        .clamp(8.0, w as f32) as u32
}

fn signature(pixels: &Pixels) -> u64 {
    let (width, height) = (pixels.width(), pixels.height());
    let bytes = pixels.as_bytes();
    let mut hash = DefaultHasher::new();
    (width, height).hash(&mut hash);
    // Hash only (but all) the inputs that can affect framing or blur.
    // The sample sets are bounded at any source resolution.
    if bytes.len() <= 16 * 1024 {
        bytes.hash(&mut hash);
    } else {
        let mut sample = |x: u32, y: u32| {
            let start = 4 * (y as usize * width as usize + x as usize);
            let value = u32::from_ne_bytes(bytes[start..start + 4].try_into().unwrap());
            hash.write_u32(value);
        };
        use backdrop_analysis::{HEIGHT, WIDTH, sample as center};
        for y in 0..HEIGHT {
            let sy = center(y, HEIGHT, height);
            for x in 0..WIDTH {
                sample(center(x, WIDTH, width), sy);
            }
        }
        let w = 2 * AMBIENT_SAMPLE_WIDTH as usize;
        let h = 2 * ambient_sample_height(width, height) as usize;
        for y in 0..h {
            let sy = center(y, h, height);
            for x in 0..w {
                sample(center(x, w, width), sy);
            }
        }
    }
    hash.finish()
}

// The shared surface paints this over the sharp art, stretched to the
// viewport. Bake the feather into the thumbnail so the center stays fully
// sharp and there is no per-frame mask, GPU blur or full-size allocation.
fn smooth_alpha(t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
}

fn ambient_textures(pixels: &Pixels) -> (Pixels, Pixels) {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let w = AMBIENT_SAMPLE_WIDTH;
    let h = ambient_sample_height(width as u32, height as u32);
    let bytes = pixels.as_bytes();
    // Four stratified samples per texel, compositing transparent pixels
    // over black before filtering to prevent hidden RGB leaking into the blur.
    let small = image::RgbImage::from_fn(w, h, |x, y| {
        let mut sum = [0u32; 3];
        use backdrop_analysis::sample;
        for dy in 0..2 {
            let sy = sample(2 * y as usize + dy, 2 * h as usize, height as u32) as usize;
            for dx in 0..2 {
                let sx = sample(2 * x as usize + dx, 2 * w as usize, width as u32) as usize;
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

    // Slint stretches each opaque edge independently to cover its inset.
    // Use a smooth shoulder inside the sharp image to hide both joins.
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

    // Reuse the same blur before applying side transparency. Keep an even
    // height so the navigation fill and its feather split on a whole row.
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

fn interest(pixels: &Pixels) -> Features {
    let (width, height) = (pixels.width(), pixels.height());
    if width == 0 || height == 0 {
        return Features {
            detail: [0.0; 24],
            ambient: Pixels::new(0, 0),
            top_ambient: Pixels::new(0, 0),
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
    let (ambient, top_ambient) = ambient_textures(pixels);
    let map = Features {
        detail,
        ambient,
        top_ambient,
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
// Reuse the decoded pixels for both layers, never reopen a path or URL.
fn source_features(image: &Image) -> Option<Features> {
    let size = image.size();
    if size.width <= size.height || size.height == 0 {
        return None;
    }
    image.to_rgba8().map(|pixels| interest(&pixels))
}

// Sample only the tiny prepared blur, never the full-resolution image.
// Compress the channel range so even deep blues stay visible on dark surfaces.
fn artwork_accent(pixels: &Pixels) -> slint::Color {
    let mut best = [0u8; 3];
    let mut chroma = 0;
    for rgb in pixels.as_bytes().chunks_exact(4).step_by(157) {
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
        weights: map.detail.into(),
        ambient: Image::from_rgba8(map.ambient),
        top_strip: Image::from_rgba8(map.top_ambient),
    }
}

// Read only the source-bound feature grid on resize. Even non-RGBA images
// and sources evicted from the shared cache need no further pixel work.
fn frame(
    art: BackdropFeatures,
    width: f32,
    height: f32,
    safe_top: f32,
    menu_end: f32,
) -> BackdropFrame {
    if !art.aspect.is_finite()
        || art.aspect <= 1.0
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
    {
        return BackdropFrame::default();
    }
    let surface_aspect = width / height;
    // A compact menu can obscure faces even without a vertical crop.
    // Keep x independent of the menu's animation through zero clearance.
    if !surface_aspect.is_finite() || (surface_aspect <= art.aspect && menu_end <= 0.0) {
        return BackdropFrame::default();
    }
    let mut detail = Map::default();
    if art.weights.row_count() != detail.len() {
        return BackdropFrame::default();
    }
    for (i, weight) in detail.iter_mut().enumerate() {
        let Some(value) = art.weights.row_data(i) else {
            return BackdropFrame::default();
        };
        *weight = value;
    }
    let crop = backdrop_geometry::compose(
        &detail,
        art.aspect,
        surface_aspect,
        safe_top / height,
        menu_end / width,
    );
    BackdropFrame {
        x: crop.x,
        y: crop.y,
        width: crop.width,
        height: crop.height,
    }
}

pub(crate) fn bind(ui: &AppWindow) {
    ui.global::<BackdropFraming>().on_features(features);
    ui.global::<BackdropFraming>().on_frame(frame);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_reframes_near_fit_art_without_stretching() {
        let art = features(Image::from_rgba8(Pixels::new(320, 180)));
        for width in [360.0, 640.0, 360.0] {
            let frame = frame(art.clone(), width, 180.0, 0.0, 0.0);
            assert!(frame.width > 0.0 && frame.height >= 1.0);
            assert!((frame.width * width / frame.height - 320.0).abs() < 0.01);
        }
        let narrow = frame(art.clone(), 288.0, 180.0, 24.0, 190.0);
        assert!(narrow.width >= 1.0 && narrow.height >= 1.0);
        for width in [0.0, -1.0, f32::NAN, f32::INFINITY, 320.0] {
            assert_eq!(frame(art.clone(), width, 180.0, 0.0, 0.0).width, 0.0);
        }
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
    fn wide_art_does_not_jump_when_the_menu_scrolls_away() {
        let mut weights = [0.0; 24];
        for i in [5, 11, 17, 23] {
            weights[i] = 1.0;
        }
        let art = BackdropFeatures {
            aspect: 3.0,
            weights: weights.into(),
            ..Default::default()
        };
        let a = frame(art.clone(), 944.0, 448.0, 1.0, 650.0);
        let b = frame(art, 944.0, 448.0, 0.0, 650.0);
        assert!(a.x < -0.3);
        assert_eq!((a.x, a.width), (b.x, b.width));
        assert!((a.y - b.y).abs() <= 1.0 / 448.0);
    }

    #[test]
    fn incomplete_feature_grid_falls_back_to_cover() {
        let art = BackdropFeatures {
            aspect: 16.0 / 9.0,
            weights: [1.0; 23].into(),
            ..Default::default()
        };
        assert_eq!(frame(art, 640.0, 180.0, 0.0, 0.0).width, 0.0);
    }

    #[test]
    fn different_upper_detail_invalidates_banner_features() {
        let mut art = Pixels::new(480, 320);
        let empty = signature(&art);
        let original = interest(&art);
        // Entirely above the first row sampled by the previous cache key.
        for row in 0..9 {
            art.make_mut_slice()[row * 480 + 320..row * 480 + 400]
                .fill(Rgba8Pixel::new(240, 240, 240, 255));
        }
        assert_ne!(signature(&art), empty);
        let changed = interest(&art);
        assert_ne!(changed.detail, original.detail);
        assert_ne!(
            changed.top_ambient.as_bytes(),
            original.top_ambient.as_bytes()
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
    fn tiny_ambient_image_cannot_leak_invisible_color() {
        let mut pixels = Pixels::new(2, 1);
        pixels.make_mut_slice().fill(Rgba8Pixel::new(255, 0, 0, 0));
        let (small, top) = ambient_textures(&pixels);
        assert!(top.as_slice().iter().all(|p| p.r == 0));
        assert!(small.as_slice().iter().all(|p| p.r == 0));
    }
}
