//! Framing in units of the shared backdrop surface (not the whole window).
//! Inset edges blend into the page color. No image work on resize.

#[derive(Clone, Copy, Debug)]
pub(crate) struct Framing {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

// Trim isolated speckles without losing two subjects on opposite sides of
// the image. Interpolate within each tile so small changes don't jump a row.
fn bounds(axis: &[f32], total: f32) -> (f32, f32) {
    let quantile = |fraction: f32| {
        let mut remaining = total * fraction;
        for (i, &weight) in axis.iter().enumerate() {
            if weight > 0.0 && remaining <= weight {
                return (i as f32 + remaining / weight) / axis.len() as f32;
            }
            remaining -= weight;
        }
        1.0
    };
    (quantile(0.08), quantile(0.92))
}

pub(crate) fn compose(weights: &[f32; 24], image_aspect: f32, surface_aspect: f32) -> Framing {
    let ratio = image_aspect / surface_aspect;
    if !ratio.is_finite() || ratio <= 0.0 || !ratio.recip().is_finite() {
        return Framing {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
    }
    let cover = ratio.recip().max(1.0);
    let mut columns = [0.0; 6];
    let mut rows = [0.0; 4];
    let mut upper_right = 0.0;
    // Remove uniform texture before estimating the subject envelope.
    let clean = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let floor = weights.iter().copied().map(clean).fold(1.0, f32::min);
    for (i, &v) in weights.iter().enumerate() {
        let weight = clean(v) - floor;
        columns[i % 6] += weight;
        rows[i / 6] += weight;
        if (3..6).contains(&i) {
            upper_right += weight;
        }
    }
    let total: f32 = rows.iter().sum();
    if total < 0.001 {
        let width = ratio.max(1.0);
        return Framing {
            x: (1.0 - width) * 0.5,
            y: (1.0 - cover) * 0.06,
            width,
            height: cover,
        };
    }

    let (left, right) = bounds(&columns, total);
    let (top, bottom) = bounds(&rows, total);
    // Keep detail above the shelves and out of the left-hand synopsis.
    // Prefer a full-bleed crop, backing off only as far as necessary.
    // Limit zoom-out to 26% of the viewport width, even on ultrawide
    // windows. An inset should still read as a backdrop, not a banner tile.
    let min_height = (0.74 / ratio).max(1.0);
    let height = (0.57 / (bottom - top))
        .min(0.65 / ((right - left) * ratio))
        .clamp(min_height, cover);
    let width = (height * ratio).min(ratio.max(1.0));
    // Pan a crop or position a slightly inset composition, without ever
    // moving a fitted edge offscreen or exposing a gap in a full-cover crop.
    let vertical_edge = 1.0 - height;
    let y = 0.345 - (top + bottom) * 0.5 * height;
    // On a near-fit crop, don't pan the first meaningful detail offscreen
    // just to move the rest of the group farther above the shelf.
    let y = if width < 1.0 && height <= 1.25 {
        let top_limit = if rows[0] > total * 0.14 && upper_right > rows[0] * 0.57 {
            // Reserve headroom for prominent detail on the exposed upper side.
            -0.015 * height
        } else {
            0.009 - top * height
        };
        y.max(top_limit)
    } else {
        y
    }
    .clamp(vertical_edge.min(0.0), vertical_edge.max(0.0));
    let edge = 1.0 - width;
    let min_x = if edge > 0.0 {
        (edge - 0.06).max(0.0)
    } else {
        edge
    };
    let x = (0.60 - (left + right) * 0.5 * width).clamp(min_x, edge.max(0.0));
    Framing {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_ensemble_keeps_middle_face_above_shelf() {
        let mut map = [0.0; 24];
        map[1] = 0.65;
        map[10] = 1.0;
        map[14] = 0.8;
        let f = compose(&map, 16.0 / 9.0, 2.7);
        assert!(f.x > 0.0 && f.width < 1.0);
        assert!(f.x + 0.25 * f.width >= 0.33);
        assert!(f.y + 0.625 * f.height <= 0.63);
        assert!(f.y + 0.125 * f.height >= 0.06);
    }

    #[test]
    fn fitted_artwork_avoids_large_black_side_margins() {
        let map = std::array::from_fn(|i| if i % 4 == 0 { 0.0 } else { 1.0 });
        for surface in [2.4, 2.7, 3.2, 4.5, 6.0] {
            for aspect in [1.50, 16.0 / 9.0, 2.1] {
                let f = compose(&map, aspect, surface);
                assert!(f.width >= 0.7399, "{f:?}");
                assert!(f.x <= 0.2601, "{f:?}");
                assert!(f.x + f.width >= 0.9399, "{f:?}");
            }
        }
    }

    #[test]
    fn fitted_crop_keeps_headroom_for_prominent_upper_right_detail() {
        let mut map = [0.0; 24];
        for i in [3, 4, 5, 9, 10, 15, 17, 21] {
            map[i] = 1.0;
        }
        let f = compose(&map, 16.0 / 9.0, 2.7);
        assert!(f.width < 1.0 && f.y >= -0.015 * f.height, "{f:?}");
    }

    #[test]
    fn isolated_low_subject_pans_instead_of_shrinking() {
        let mut map = [0.0; 24];
        map[16] = 1.0;
        let f = compose(&map, 1.6, 3.2);
        assert_eq!(f.width, 1.0);
        assert!((0.06..0.63).contains(&(f.y + 0.625 * f.height)));
    }

    #[test]
    fn flat_maps_keep_cover() {
        for v in [0.0, 0.04, f32::NAN] {
            let f = compose(&[v; 24], 1.6, 3.2);
            assert_eq!((f.x, f.y, f.width, f.height), (0.0, -0.06, 1.0, 2.0));
        }
    }

    #[test]
    fn bounded_edges_and_no_distortion() {
        for i in 0..24 {
            let mut map = [0.0; 24];
            map[i] = 1.0;
            for surface in [1.1, 1.7, 2.4, 3.2, 5.0] {
                let f = compose(&map, 1.85, surface);
                let edge = 1.0 - f.height;
                assert!((edge.min(0.0)..=edge.max(0.0)).contains(&f.y));
                assert!(f.height >= 0.75);
                assert!((f.width * surface / f.height - 1.85).abs() < 1e-5);
                assert!(f.x <= (1.0 - f.width).max(0.0));
                assert!(f.x >= (1.0 - f.width).min(0.0));
            }
        }
    }
}
