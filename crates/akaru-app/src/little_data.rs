use akaru_servers::MediaVersion;
use akaru_types::VersionId;

const TALL_ENOUGH: u32 = 720;

pub(crate) fn rank(height: u32) -> (u8, i64) {
    match height {
        0 => (0, 0),
        1..=TALL_ENOUGH => (2, i64::from(height)),
        _ => (1, -i64::from(height)),
    }
}

pub(crate) fn smaller_version(
    versions: &[MediaVersion],
    selected: &VersionId,
) -> Option<VersionId> {
    let height = versions
        .iter()
        .find(|version| version.id == *selected)?
        .height?;
    let smaller = versions
        .iter()
        .filter(|version| version.height.is_some_and(|other| other < height))
        .max_by_key(|version| rank(version.height.unwrap_or_default()))?;

    (height > TALL_ENOUGH).then(|| smaller.id.clone())
}

#[cfg(test)]
mod tests {
    use akaru_servers::MediaVersion;
    use akaru_types::VersionId;

    use super::{rank, smaller_version};

    fn version(id: &str, height: Option<u32>) -> MediaVersion {
        MediaVersion {
            id: VersionId::new(id),
            name: None,
            width: None,
            height,
            parts: Vec::new(),
            audio_languages: Vec::new(),
            subtitles: Vec::new(),
        }
    }

    fn chosen(heights: &[(&str, Option<u32>)], selected: &str) -> Option<String> {
        let versions: Vec<_> = heights
            .iter()
            .map(|(id, height)| version(id, *height))
            .collect();

        smaller_version(&versions, &VersionId::new(selected)).map(|id| id.as_str().to_owned())
    }

    #[test]
    fn the_largest_version_that_is_not_taller_than_720_lines_is_taken() {
        let offered = [
            ("uhd", Some(2160)),
            ("fhd", Some(1080)),
            ("hd", Some(720)),
            ("sd", Some(480)),
        ];

        assert_eq!(chosen(&offered, "uhd").as_deref(), Some("hd"));
        assert_eq!(chosen(&offered, "fhd").as_deref(), Some("hd"));
        assert_eq!(chosen(&offered[..2], "uhd").as_deref(), Some("fhd"));
    }

    #[test]
    fn a_small_or_only_version_stays() {
        let offered = [("hd", Some(720)), ("sd", Some(480))];

        assert_eq!(chosen(&offered, "hd"), None);
        assert_eq!(chosen(&[("uhd", Some(2160))], "uhd"), None);
        assert_eq!(chosen(&[("uhd", Some(2160)), ("odd", None)], "uhd"), None);
        assert_eq!(chosen(&[("odd", None), ("hd", Some(720))], "odd"), None);
    }

    #[test]
    fn heights_are_ranked_for_little_data() {
        let mut heights = [0, 2160, 480, 1080, 720];

        heights.sort_by_key(|height| std::cmp::Reverse(rank(*height)));

        assert_eq!(heights, [720, 480, 1080, 2160, 0]);
    }
}
