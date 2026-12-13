#[cfg(test)]
use image::{DynamicImage, GenericImageView};

const WIDTH: usize = 96;
const HEIGHT: usize = 64;
const CELL: usize = 16;

type Color = [u8; 3];

fn contrast(a: Color, b: Color) -> f32 {
    // Include chroma edges (e.g. cel shading), ignoring low-level compression noise.
    let delta = u16::from(a[0].abs_diff(b[0]))
        + 2 * u16::from(a[1].abs_diff(b[1]))
        + u16::from(a[2].abs_diff(b[2]));
    f32::from(delta.saturating_sub(20).min(400))
}

#[cfg(test)]
fn analyze(image: &DynamicImage) -> [f32; 24] {
    analyze_rgba(image.width(), image.height(), |x, y| {
        image.get_pixel(x, y).0
    })
}

/// Relative visual detail, row-major 6×4. Zero mass means no useful framing signal.
/// Run once on the decoded artwork, not on the render thread or during resize.
pub(crate) fn analyze_rgba(
    width: u32,
    height: u32,
    read: impl Fn(u32, u32) -> [u8; 4],
) -> [f32; 24] {
    let mut mass = [0.0; 24];
    if width == 0 || height == 0 {
        return mass;
    }

    // Sample cell centers directly: even a 4K source costs only 6144 pixel reads.
    let sample = |i: usize, n: usize, extent: u32| {
        ((2 * i + 1) as u64 * u64::from(extent) / (2 * n) as u64) as u32
    };
    let mut pixels = [[0u8; 3]; WIDTH * HEIGHT];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let x = sample(i % WIDTH, WIDTH, width);
        let y = sample(i / WIDTH, HEIGHT, height);
        let [r, g, b, alpha] = read(x, y);
        *pixel = [r, g, b].map(|c| (u16::from(c) * u16::from(alpha) / 255) as u8);
    }

    // Discount edges shared across an entire scanline (letterbox, pillarbox,
    // flat horizons). Local strokes and corners contribute in both directions.
    let gradient = |i: usize| {
        let p = pixels[i];
        (contrast(p, pixels[i + 1]), contrast(p, pixels[i + WIDTH]))
    };
    let mut columns = [0.0; WIDTH];
    let mut rows = [0.0; HEIGHT];
    for (y, row) in rows.iter_mut().enumerate().take(HEIGHT - 1) {
        for (x, column) in columns.iter_mut().enumerate().take(WIDTH - 1) {
            let (dx, dy) = gradient(y * WIDTH + x);
            *column += dx;
            *row += dy;
        }
    }
    let mut active = 0;
    for (y, row) in rows.iter().enumerate().take(HEIGHT - 2).skip(1) {
        for (x, column) in columns.iter().enumerate().take(WIDTH - 2).skip(1) {
            let (dx, dy) = gradient(y * WIDTH + x);
            let dx = (dx - column / (HEIGHT - 1) as f32).max(0.0);
            let dy = (dy - row / (WIDTH - 1) as f32).max(0.0);
            if dx + dy > 0.0 {
                active += 1;
            }
            mass[y / CELL * 6 + x / CELL] += dx + dy + dx.min(dy);
        }
    }

    // A single bright speck can affect three gradient locations.
    if active < 4 {
        return [0.0; 24];
    }

    // Compress dense textures so a single busy region doesn't drown out the cast.
    for value in &mut mass {
        *value = value.sqrt();
    }
    let total: f32 = mass.iter().sum();
    if total > 0.0 {
        for value in &mut mass {
            *value /= total;
        }
    }
    mass
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn scene(paint: impl Fn(u32, u32) -> u8) -> [f32; 24] {
        analyze(&DynamicImage::ImageRgba8(RgbaImage::from_fn(
            96,
            64,
            |x, y| Rgba([paint(x, y), 0, 0, 255]),
        )))
    }

    #[test]
    fn bounds_work_for_large_sources() {
        let reads = std::cell::Cell::new(0);
        analyze_rgba(u32::MAX, 4320, |x, y| {
            assert!(x < u32::MAX && y < 4320);
            reads.set(reads.get() + 1);
            [0; 4]
        });
        assert_eq!(reads.get(), 96 * 64);
    }

    #[test]
    fn no_signal_for_empty_flat_or_letterboxed_fields() {
        assert_eq!(
            scene(|x, y| if (x, y) == (34, 18) { 255 } else { 0 }),
            [0.0; 24]
        );
        for (w, h) in [(0, 0), (1, 1), (1024, 600)] {
            assert_eq!(analyze(&DynamicImage::new_rgb8(w, h)), [0.0; 24]);
        }
        assert_eq!(
            scene(|_, y| if (9..55).contains(&y) { 200 } else { 0 }),
            [0.0; 24]
        );
        assert_eq!(
            scene(|x, _| if (8..88).contains(&x) { 120 } else { 0 }),
            [0.0; 24]
        );
    }

    #[test]
    fn retains_distributed_detail_and_dim_subjects() {
        let scores = scene(|x, y| match (x, y) {
            (19..=27, 20..=28) => 45,
            (66..=77, 35..=44) if x % 3 != 0 => 255,
            _ => 0,
        });
        assert!(scores[7] > 0.1 && scores[16] > scores[7]);
        assert!((scores.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(scores.iter().all(|v| v.is_finite() && *v >= 0.0));
    }

    #[test]
    fn transparent_artwork_contributes_no_hidden_detail() {
        let pixels = RgbaImage::from_fn(8, 8, |x, y| Rgba([if x == y { 255 } else { 0 }, 0, 0, 0]));
        assert_eq!(analyze(&DynamicImage::ImageRgba8(pixels)), [0.0; 24]);
    }
}
