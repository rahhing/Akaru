use std::f64::consts::PI;

const REACH: f64 = 16.0;

fn divisor(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { divisor(b, a % b) }
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

fn fade(x: f64) -> f64 {
    0.42 + 0.5 * (PI * x).cos() + 0.08 * (2.0 * PI * x).cos()
}

pub(super) fn resample(input: Vec<f32>, from: u32, to: u32) -> Vec<f32> {
    if from == to || from == 0 || to == 0 {
        return input;
    }

    let shared = divisor(from, to);
    let (step, phases) = ((from / shared) as usize, (to / shared) as usize);
    let kept = f64::from(to.min(from)) / f64::from(from) * 0.95;
    let reach = (REACH / kept).ceil();
    let taps = 2 * reach as usize;

    let filters = (0..phases)
        .map(|phase| {
            let between = phase as f64 / phases as f64;
            let weights = (0..taps)
                .map(|tap| {
                    let away = tap as f64 + 1.0 - reach - between;

                    (kept * sinc(kept * away) * fade((away / reach).clamp(-1.0, 1.0))) as f32
                })
                .collect::<Vec<_>>();
            let total = weights.iter().sum::<f32>();

            weights
                .into_iter()
                .map(|weight| weight / total)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let lead = taps / 2 - 1;
    let length = (input.len() as u64 * phases as u64).div_ceil(step as u64) as usize;

    let mut padded = vec![0.0; lead];

    padded.extend(input);
    padded.resize(padded.len() + taps, 0.0);

    (0..length)
        .map(|index| {
            let place = index * step;
            let window = &padded[place / phases..][..taps];

            filters[place % phases]
                .iter()
                .zip(window)
                .map(|(weight, sample)| weight * sample)
                .sum()
        })
        .collect()
}
