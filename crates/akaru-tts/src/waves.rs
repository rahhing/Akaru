const LANES: usize = 16;

#[inline(always)]
fn total(row: &[f32], value: impl Fn(f32) -> f32) -> f32 {
    let (groups, rest) = row.as_chunks::<LANES>();
    let mut sums = [0.0; LANES];

    for group in groups {
        for (sum, x) in sums.iter_mut().zip(group) {
            *sum += value(*x);
        }
    }
    sums.iter().sum::<f32>() + rest.iter().map(|x| value(*x)).sum::<f32>()
}

#[inline(always)]
fn restyle(row: &mut [f32], scale: f32, shift: f32) {
    let count = row.len() as f32;
    let mean = total(row, |x| x) / count;

    let spread = total(row, |x| (x - mean) * (x - mean)) / count;
    let factor = scale / (spread + 1e-5).sqrt();

    for value in row {
        *value = (*value - mean) * factor + shift;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
fn restyle_wide(row: &mut [f32], scale: f32, shift: f32) {
    restyle(row, scale, shift);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn restyle_medium(row: &mut [f32], scale: f32, shift: f32) {
    restyle(row, scale, shift);
}

pub(crate) fn instance_style(row: &mut [f32], scale: f32, shift: f32) {
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx512f") {
            return unsafe { restyle_wide(row, scale, shift) };
        }
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            return unsafe { restyle_medium(row, scale, shift) };
        }
    }
    restyle(row, scale, shift);
}

#[inline(always)]
fn half_turn_sine(angle: f32) -> f32 {
    let turns = angle * std::f32::consts::FRAC_1_PI;
    let x = (turns - turns.round_ties_even()) * std::f32::consts::PI;
    let y = x * x;

    x * (1.0
        + y * (-0.166_666_67 + y * (0.008_333_333 + y * (-0.000_198_412_7 + y * 2.755_731_9e-6))))
}

#[inline(always)]
fn apply(row: &mut [f32], alpha: f32, beta: f32) {
    for value in row {
        let sine = half_turn_sine(*value * alpha);

        *value += sine * sine * beta;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
fn apply_wide(row: &mut [f32], alpha: f32, beta: f32) {
    apply(row, alpha, beta);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn apply_medium(row: &mut [f32], alpha: f32, beta: f32) {
    apply(row, alpha, beta);
}

pub(crate) fn snake(row: &mut [f32], alpha: f32, beta: f32) {
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx512f") {
            return unsafe { apply_wide(row, alpha, beta) };
        }
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            return unsafe { apply_medium(row, alpha, beta) };
        }
    }
    apply(row, alpha, beta);
}

#[cfg(any(test, target_arch = "x86_64"))]
#[inline(always)]
fn apply_rows(rows: &mut [f32], alphas: &[f32], betas: &[f32]) {
    for row in rows.chunks_exact_mut(alphas.len()) {
        for ((value, alpha), beta) in row.iter_mut().zip(alphas).zip(betas) {
            let sine = half_turn_sine(*value * alpha);

            *value += sine * sine * beta;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
fn apply_rows_wide(rows: &mut [f32], alphas: &[f32], betas: &[f32]) {
    apply_rows(rows, alphas, betas);
}

#[cfg(any(test, target_arch = "x86_64"))]
pub(crate) fn snakes(rows: &mut [f32], alphas: &[f32], betas: &[f32]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx512f") {
        return unsafe { apply_rows_wide(rows, alphas, betas) };
    }
    apply_rows(rows, alphas, betas);
}

#[cfg(test)]
mod tests {
    use super::{snake, snakes};

    #[test]
    fn rows_and_columns_get_the_same_periodic_activation() {
        let source = (0..60).map(|i| i as f32 * 0.31 - 7.0).collect::<Vec<_>>();
        let mut rows = source.clone();

        snakes(&mut rows, &[0.5, 1.7, 2.0], &[0.3, 0.6, 1.0]);

        let mut column = source
            .iter()
            .skip(1)
            .step_by(3)
            .copied()
            .collect::<Vec<_>>();

        snake(&mut column, 1.7, 0.6);

        for (a, b) in rows.iter().skip(1).step_by(3).zip(column) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn periodic_activation_matches_the_exact_sine_over_a_wide_range() {
        let source = (-4000..4000).map(|i| i as f32 * 0.013).collect::<Vec<_>>();
        let mut fast = source.clone();

        snake(&mut fast, 1.7, 0.6);

        for (x, y) in source.iter().zip(fast) {
            let exact = f64::from(*x) + (f64::from(*x) * f64::from(1.7f32)).sin().powi(2) * 0.6;

            assert!((f64::from(y) - exact).abs() < 2e-5, "{x}: {y} {exact}");
        }
    }
}
