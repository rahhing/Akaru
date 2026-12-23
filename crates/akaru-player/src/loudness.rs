pub const FULL_VOLUME: f64 = 100.0;
pub const VOLUME_LIMIT: f64 = 150.0;

pub(crate) const FILTER_LABEL: &str = "@akaru-loudness";
pub(crate) const FILTER_NAME: &str = "akaru-loudness";
pub(crate) const GAIN_STAGE: &str = "volume";

const LOUDEST_DECIBELS: f64 = 9.0;
const DECIBELS_PER_DECADE: f64 = 20.0;
const PEAK: f64 = 0.97;
const GLIDE_SAMPLES: u32 = 64;
const GLIDE_RATIO: f64 = 1.02;

pub fn gain(percent: f64) -> f64 {
    let above = percent.clamp(FULL_VOLUME, VOLUME_LIMIT) / FULL_VOLUME;
    let decibels = LOUDEST_DECIBELS * above.log(VOLUME_LIMIT / FULL_VOLUME);

    10f64.powf(decibels / DECIBELS_PER_DECADE)
}

pub(crate) fn glide(percent: f64) -> String {
    let target = gain(percent);

    format!("if(isnan(volume),1,clip({target:.5},volume/{GLIDE_RATIO},volume*{GLIDE_RATIO}))")
}

pub(crate) fn filter(percent: f64) -> String {
    let glide = glide(percent);

    format!(
        "{FILTER_LABEL}:lavfi=[asetnsamples=n={GLIDE_SAMPLES}:p=0,\
         volume=eval=frame:volume='{glide}',\
         alimiter=limit={PEAK}:level=disabled:latency=1]"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gain_grows_evenly_from_nothing_to_nine_decibels() {
        let decibels = |percent: f64| 20.0 * gain(percent).log10();
        let steps: Vec<f64> = (0..10)
            .map(|step| {
                let from = FULL_VOLUME + f64::from(step) * 5.0;

                decibels(from + 5.0) - decibels(from)
            })
            .collect();

        assert_eq!(gain(40.0), 1.0);
        assert_eq!(gain(100.0), 1.0);
        assert!((decibels(150.0) - 9.0).abs() < 1e-9);
        assert_eq!(gain(400.0), gain(150.0));

        assert!(steps.iter().all(|step| (0.7..1.2).contains(step)));
        assert!(steps.windows(2).all(|pair| pair[1] < pair[0]));
    }
}
