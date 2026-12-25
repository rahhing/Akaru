pub(super) const ENGLISH: &str =
    "The sea was calm, and the last of the sunlight danced across the water.";
const LINES: [(&str, &str); 10] = [
    (
        "de",
        "Das Meer war ruhig, und das letzte Licht der Sonne tanzte über das Wasser.",
    ),
    (
        "es",
        "El mar estaba en calma, y la última luz del sol bailaba sobre el agua.",
    ),
    (
        "fr",
        "La mer était calme, et les derniers rayons du soleil dansaient sur l’eau.",
    ),
    (
        "it",
        "Il mare era calmo, e l’ultima luce del sole danzava sull’acqua.",
    ),
    ("ja", "海は静かで、最後の日の光が水面に揺れていた。"),
    (
        "ko",
        "바다는 고요했고, 마지막 햇살이 물 위에서 춤추고 있었다.",
    ),
    (
        "nl",
        "De zee was kalm, en het laatste zonlicht danste over het water.",
    ),
    (
        "pt",
        "O mar estava calmo, e a última luz do sol dançava sobre a água.",
    ),
    (
        "ru",
        "Море было спокойно, и последний свет солнца танцевал на воде.",
    ),
    ("zh", "大海很平静，最后一缕阳光在水面上跳动。"),
];

pub(super) fn line_for(tag: &str) -> &'static str {
    let language = tag.split(['-', '_']).next().unwrap_or(tag);

    LINES
        .iter()
        .find(|(code, _)| language.eq_ignore_ascii_case(code))
        .map_or(ENGLISH, |(_, line)| line)
}

#[cfg(test)]
mod tests {
    use super::{ENGLISH, line_for};

    #[test]
    fn a_voice_is_tried_with_a_line_in_its_own_language() {
        assert!(line_for("de-AT").starts_with("Das Meer"));
        assert!(line_for("ja_JP").starts_with('海'));
        assert_eq!(line_for("en-GB"), ENGLISH);
        assert_eq!(line_for(""), ENGLISH);
    }
}
