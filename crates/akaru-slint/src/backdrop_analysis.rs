//! Artwork salience, not face recognition. Local contrast at two scales keeps
//! broad silhouettes competitive with small, dense details like lettering.
pub(crate) const WIDTH: usize = 96;
pub(crate) const HEIGHT: usize = 64;

pub(crate) fn sample(i: usize, n: usize, extent: u32) -> u32 {
    ((2 * i + 1) as u64 * u64::from(extent) / (2 * n) as u64) as u32
}
type Color = [u8; 3];

fn contrast(a: Color, b: Color, threshold: u16) -> f32 {
    // Include chroma edges (e.g. cel shading), ignoring compression noise.
    let delta = u16::from(a[0].abs_diff(b[0]))
        + 2 * u16::from(a[1].abs_diff(b[1]))
        + u16::from(a[2].abs_diff(b[2]));
    f32::from(delta.saturating_sub(threshold).min(400))
}

fn detail<const W: usize, const H: usize>(pixels: &[[Color; W]; H], threshold: u16) -> [f32; 24] {
    // Include all four borders. Only skip the missing neighbor, not the
    // other direction: a subject can run right up to the edge of the art.
    let gradient = |x: usize, y: usize| {
        let p = pixels[y][x];
        let dx = contrast(p, pixels[y][(x + 1).min(W - 1)], threshold);
        let dy = contrast(p, pixels[(y + 1).min(H - 1)][x], threshold);
        (dx, dy)
    };
    // Discount edges shared across an entire scanline (letterbox, pillarbox,
    // flat horizons). Local strokes and corners contribute in both directions.
    let mut columns = [0.0; W];
    let mut rows = [0.0; H];
    for (y, row) in rows.iter_mut().enumerate() {
        for (x, column) in columns.iter_mut().enumerate() {
            let (dx, dy) = gradient(x, y);
            *column += dx;
            *row += dy;
        }
    }
    let mut mass = [0.0; 24];
    let mut active = 0;
    for (y, row) in rows.iter().enumerate() {
        for (x, column) in columns.iter().enumerate() {
            let (dx, dy) = gradient(x, y);
            let dx = (dx - column / H as f32).max(0.0);
            let dy = (dy - row / W as f32).max(0.0);
            if dx + dy > 0.0 {
                active += 1;
            }
            mass[y / (H / 4) * 6 + x / (W / 6)] += dx + dy + dx.min(dy);
        }
    }
    // A single bright speck can affect three gradient locations.
    if active < 4 {
        return [0.0; 24];
    }
    mass.map(f32::sqrt)
}

/// Relative visual detail, row-major 6×4. Zero mass means no useful framing signal.
/// Run once on the decoded artwork, not on the render thread or during resize.
pub(crate) fn analyze_rgba(
    width: u32,
    height: u32,
    read: impl Fn(u32, u32) -> [u8; 4],
) -> [f32; 24] {
    if width == 0 || height == 0 {
        return [0.0; 24];
    }

    // Sample cell centers directly: even a 4K source costs only 6144 pixel reads.
    let mut pixels = [[[0u8; 3]; WIDTH]; HEIGHT];
    for (y, row) in pixels.iter_mut().enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let [r, g, b, alpha] = read(sample(x, WIDTH, width), sample(y, HEIGHT, height));
            *pixel = [r, g, b].map(|c| (u16::from(c) * u16::from(alpha) / 255) as u8);
        }
    }

    // Box filtering damps grain before using a lower contrast threshold.
    // Reuse the samples so there are no extra source reads or allocations.
    let mut coarse = [[[0u8; 3]; WIDTH / 2]; HEIGHT / 2];
    for (y, row) in coarse.iter_mut().enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            *pixel = std::array::from_fn(|c| {
                let p = |i: usize, j: usize| u16::from(pixels[y * 2 + i][x * 2 + j][c]);
                ((p(0, 0) + p(0, 1) + p(1, 0) + p(1, 1) + 2) / 4) as u8
            });
        }
    }
    let mut mass = detail(&pixels, 20);
    for (value, broad) in mass.iter_mut().zip(detail(&coarse, 12)) {
        *value += 2.0 * broad;
    }
    // A near-uniform texture has no preferred framing. Don't amplify the
    // random differences between tiles into an apparently strong subject.
    let total: f32 = mass.iter().sum();
    let peak = mass.iter().copied().fold(0.0, f32::max);
    if peak <= 1.2 * total / 24.0 {
        return [0.0; 24];
    }
    // Compress isolated shapes more strongly so dense costume detail does
    // not drown out a smaller head. On busy backgrounds retain contrast.
    if mass.iter().filter(|v| **v > 0.0).count() <= 12 {
        mass = mass.map(f32::sqrt);
        let compressed_total: f32 = mass.iter().sum();
        return mass.map(|value| value / compressed_total);
    }
    mass.map(|value| value / total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(paint: impl Fn(u32, u32) -> u8) -> [f32; 24] {
        analyze_rgba(96, 64, |x, y| [paint(x, y), 0, 0, 255])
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
            assert_eq!(analyze_rgba(w, h, |_, _| [0, 0, 0, 255]), [0.0; 24]);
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
        assert_eq!(
            analyze_rgba(8, 8, |x, y| [if x == y { 255 } else { 0 }, 0, 0, 0]),
            [0.0; 24]
        );
    }

    #[test]
    fn keeps_edge_detail_at_every_boundary() {
        for i in [0, 5, 18, 23] {
            let scores = scene(|x, y| {
                let x = if i % 6 == 0 { x } else { 95 - x };
                let y = if i < 6 { y } else { 63 - y };
                if x < 9 && y == 0 { 180 } else { 0 }
            });
            assert_eq!(scores[i], 1.0);
        }
    }

    #[test]
    fn recognizes_dim_shapes_without_chasing_grain() {
        let quiet = scene(|x, y| if x < 10 && y < 10 { 18 } else { 0 });
        assert_eq!(quiet[0], 1.0);
        let noise = analyze_rgba(96, 64, |x, y| {
            let seed = (x + y * 96).wrapping_mul(0x9e3779b9);
            let n = ((seed ^ (seed >> 16)) & 31) as u8;
            [n, n, n, 255]
        });
        assert_eq!(noise, [0.0; 24]);
    }

    #[test]
    fn jumping_silhouette_retains_upper_detail_despite_busy_lower_costume() {
        let scores = scene(|x, y| match (x, y) {
            (64..=74, 0..=12) => 80,
            (64..=79, 18..=36) if (x + y) % 2 == 0 => 255,
            (_, 37..=58) if x.abs_diff(68) == (y - 37) / 2 => 120,
            _ => 0,
        });
        assert!(scores[3] + scores[4] > 0.14, "{scores:?}");
    }
}
