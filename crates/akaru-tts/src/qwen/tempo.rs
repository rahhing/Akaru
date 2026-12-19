use super::Error;

pub(super) fn validate(speed: f32) -> Result<(), Error> {
    if !(0.5..=2.0).contains(&speed) {
        return Err(Error::Speed(speed));
    }
    Ok(())
}

fn similarity(left: &[f32], right: &[f32]) -> f32 {
    let mut dot = 0.0;
    let mut energy = 1e-12;

    for (a, b) in left.iter().zip(right).step_by(4) {
        dot += a * b;
        energy += b * b;
    }

    dot / energy.sqrt()
}

pub(super) fn stretch(input: Vec<f32>, rate: u32, speed: f32) -> Vec<f32> {
    if speed == 1.0 {
        return input;
    }

    let target = (input.len() as f64 / f64::from(speed)).round() as usize;
    let hop = (rate as usize / 50).min(input.len() / 2);
    let window = 2 * hop;

    if hop == 0 || target <= window {
        return input.into_iter().cycle().take(target).collect();
    }

    let mut output = Vec::with_capacity(target);

    output.extend_from_slice(&input[..window]);
    while output.len() < target {
        let start = output.len() - hop;
        let center = ((start as f32 * speed).round() as usize).min(input.len() - window);
        let left = center.saturating_sub(hop / 2);
        let right = (center + hop / 2).min(input.len() - window);
        let previous = &output[start..];
        let mut best = center;

        let mut score = similarity(previous, &input[center..]);

        for offset in left..=right {
            let candidate = similarity(previous, &input[offset..]);

            if candidate > score {
                score = candidate;
                best = offset;
            }
        }

        let frame = &input[best..best + window];

        for (i, sample) in output[start..].iter_mut().enumerate() {
            let weight = i as f32 / hop as f32;

            *sample += weight * (frame[i] - *sample);
        }

        let count = hop.min(target - output.len());

        output.extend_from_slice(&frame[hop..hop + count]);
    }

    output
}

#[cfg(test)]
mod tests {
    use super::stretch;

    #[test]
    fn tempo_preserves_pitch_and_reaches_the_requested_sample_count() {
        let samples = (0..24000)
            .map(|i| (i as f32 * std::f32::consts::TAU * 183.0 / 24000.).sin())
            .collect::<Vec<_>>();

        for speed in [0.5, 0.8, 1.0, 1.25, 2.0] {
            let audio = stretch(samples.clone(), 24000, speed);
            let crossings = audio
                .windows(2)
                .filter(|pair| pair[0] <= 0. && pair[1] > 0.)
                .count();

            let pitch = crossings as f32 * 24000. / audio.len() as f32;

            assert_eq!(audio.len(), (24000. / speed).round() as usize);
            assert!((pitch - 183.).abs() <= 2., "{pitch} at {speed}");
        }

        assert_eq!(stretch(samples.clone(), 24000, 1.), samples);
        assert_eq!(stretch(vec![0.; 960], 24000, 0.5), vec![0.; 1920]);
        assert!(stretch(Vec::new(), 24000, 2.).is_empty());
    }
}
