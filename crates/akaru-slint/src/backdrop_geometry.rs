//! Framing in units of the shared backdrop surface (not the whole window).
//! Inset edges blend into the ambient blur. No image work on resize.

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

/// Menu bounds are fractions of the backdrop surface; zero disables avoidance.
pub(crate) fn compose(
    weights: &[f32; 24],
    image_aspect: f32,
    surface_aspect: f32,
    safe_top: f32,
    menu_end: f32,
) -> Framing {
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
    // A broad scene should still fill most of the viewport. For a tall
    // subject, allow the ambient blur to extend farther if the normal crop
    // would hide its lower half. Look for an adjacent pair dominating the
    // upper band (over half of that row's detail), not just busy texture.
    // Source columns are not screen columns: fitting a tall subject can
    // bring even the left edge out from under the synopsis.
    let protection = ((rows[0] / total - 0.02) / 0.06).clamp(0.0, 1.0);
    let upper_pair = weights[..6]
        .windows(2)
        .map(|pair| clean(pair[0]) + clean(pair[1]) - 2.0 * floor)
        .fold(0.0, f32::max);
    let concentration = ((upper_pair / rows[0].max(f32::EPSILON) - 0.5) / 0.08).clamp(0.0, 1.0);
    let vertical_span = ((bottom - top - 0.50) / 0.22).clamp(0.0, 1.0);
    let fit = protection * concentration * vertical_span;
    let min_height = ((0.74 - 0.24 * fit) / ratio).max(1.0);
    let height = (0.57 / (bottom - top))
        .min(0.65 / ((right - left) * ratio))
        .clamp(min_height, cover);
    let width = (height * ratio).min(ratio.max(1.0));
    // Pan a crop or position a slightly inset composition, without ever
    // moving a fitted edge offscreen or exposing a gap in a full-cover crop.
    let centered = 0.345 - (top + bottom) * 0.5 * height;
    // On wide windows a tall subject won't fit above the shelf. Keep the
    // head or lettering, not the midpoint of the body. The top quartile is
    // too coarse to locate the hairline, so protect the entire source edge
    // as top detail approaches the 8% trimmed by bounds(). Fade
    // this constraint in so a few stray pixels don't pin a low subject.
    let top_limit = (0.009 - top * height).min(0.0) * (1.0 - protection);
    let y = centered.max(top_limit).clamp(1.0 - height, 0.0);
    let edge = 1.0 - width;
    let min_x = if edge > 0.0 {
        (edge - (0.06 + 0.10 * fit)).max(0.0)
    } else {
        edge
    };
    let x = (0.60 - (left + right) * 0.5 * width).clamp(min_x, edge.max(0.0));
    // On compact layouts the menu can cover the face even with no crop.
    // Project the upper detail into the fitted surface, fading the offset
    // out as the subject clears the menu. The ambient layer fills the gap.
    let y = if safe_top > 0.0 && menu_end > 0.0 && fit > 0.0 {
        let upper_center = weights[..6]
            .iter()
            .enumerate()
            .map(|(i, &v)| (i as f32 + 0.5) * (clean(v) - floor))
            .sum::<f32>()
            / (6.0 * rows[0]);
        let subject_x = x + upper_center * width;
        let compact = ((menu_end - 0.32) / 0.14).clamp(0.0, 1.0);
        let overlap = ((menu_end - subject_x) / 0.05).clamp(0.0, 1.0);
        y + safe_top.min(0.16) * compact * overlap * fit
    } else {
        y
    };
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

    fn compose(weights: &[f32; 24], image_aspect: f32, surface_aspect: f32) -> Framing {
        super::compose(weights, image_aspect, surface_aspect, 0.0, 0.0)
    }

    #[test]
    fn compact_menu_moves_only_obscured_tall_subjects() {
        let mut map = [0.0; 24];
        for i in [2, 8, 14, 20] {
            map[i] = 1.0;
        }
        let art = 16.0 / 9.0;
        let surface = 960.0 / 448.0;
        let safe = 56.0 / 448.0;
        let f = super::compose(&map, art, surface, safe, 0.63);
        assert!(f.y + f.height * 0.016 >= safe, "{f:?}");
        assert!(f.y <= 0.16 && f.y + f.height >= 1.0);
        assert!((f.width * surface / f.height - art).abs() < 1e-5);
        assert_eq!(super::compose(&map, art, surface, safe, 0.30).y, 0.0);
        map.rotate_right(2);
        assert_eq!(super::compose(&map, art, surface, safe, 0.63).y, 0.0);
        let broad = std::array::from_fn(|i| if i % 4 == 0 { 0.0 } else { 1.0 });
        assert_eq!(super::compose(&broad, art, surface, safe, 0.70).y, 0.0);
    }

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

        // The old cut-off removed upper-edge protection between these widths.
        let a = compose(&map, 1.6, 2.702);
        let b = compose(&map, 1.6, 2.703);
        let crown = |f: Framing| f.y + 0.06 * f.height;
        assert!(crown(a) > 0.0 && crown(b) > 0.0);
        assert!((crown(a) - crown(b)).abs() < 0.001);
    }

    #[test]
    fn tall_subject_keeps_head_at_wide_and_ultrawide_sizes() {
        for column in 0..6 {
            let mut map = [0.0; 24];
            for (row, mass) in [0.25, 0.8, 1.0, 0.9].into_iter().enumerate() {
                map[row * 6 + column] = mass;
            }
            for aspect in [1.5, 16.0 / 9.0, 2.0] {
                for surface in [1.8, 2.7, 3.25, 4.5, 6.0] {
                    let f = compose(&map, aspect, surface);
                    assert_eq!(f.y, 0.0, "{f:?}");
                    assert!(f.y + f.height * 0.18 < 0.63, "{f:?}");
                    if surface >= 4.5 && column < 2 {
                        let subject_x = f.x + (column as f32 + 0.5) / 6.0 * f.width;
                        assert!(subject_x > 0.40, "{f:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn concentrated_upper_detail_on_a_tall_figure_relaxes_fill() {
        // Centered figure against a detailed sky, with the head close to
        // the top edge and substantial detail continuing to the bottom.
        let map = [
            0.28, 0.55, 0.60, 0.56, 0.00, 0.00, 0.46, 0.40, 0.62, 0.62, 0.11, 0.25, 0.47, 0.34,
            0.55, 0.58, 0.52, 0.41, 0.42, 0.41, 0.42, 0.39, 0.61, 0.43,
        ];
        for aspect in [2.77, 3.25, 4.0, 5.0] {
            let f = compose(&map, 16.0 / 9.0, aspect);
            assert!((0.4999..0.70).contains(&f.width), "{f:?}");
            assert!(f.x <= 0.5001 && f.x + f.width >= 0.8399);
            assert!(f.x + 0.378 * f.width >= 0.48);
            assert_eq!(f.y, 0.0);
            assert!(f.y + f.height * 0.19 < 0.4);
        }
    }

    #[test]
    fn sparse_sky_noise_does_not_pin_a_lower_subject() {
        let mut map = [0.0; 24];
        map[3] = 0.01;
        map[16] = 1.0;
        let f = compose(&map, 1.6, 3.2);
        assert!((0.06..0.63).contains(&(f.y + 0.625 * f.height)));
    }

    #[test]
    fn resizing_does_not_snap_past_the_upper_titles() {
        let mut map = [0.0; 24];
        map[2..6].fill(0.125);
        map[10] = 1.0;
        map[15] = 0.9;
        map[20] = 0.75;
        let mut previous = compose(&map, 16.0 / 9.0, 1.0);
        for step in 101..=500 {
            let f = compose(&map, 16.0 / 9.0, step as f32 / 100.0);
            assert!((f.y - previous.y).abs() < 0.01);
            assert!(f.y >= -0.015 * f.height);
            previous = f;
        }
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
