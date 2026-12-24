const NAMES: &[(&[&str], &str)] = &[
    (&["af", "afr"], "Afrikaans"),
    (&["ar", "ara"], "Arabic"),
    (&["az", "aze"], "Azerbaijani"),
    (&["be", "bel"], "Belarusian"),
    (&["bg", "bul"], "Bulgarian"),
    (&["bn", "ben"], "Bengali"),
    (&["bs", "bos"], "Bosnian"),
    (&["ca", "cat"], "Catalan"),
    (&["cs", "ces", "cze"], "Czech"),
    (&["cy", "cym", "wel"], "Welsh"),
    (&["da", "dan"], "Danish"),
    (&["de", "deu", "ger"], "German"),
    (&["el", "ell", "gre"], "Greek"),
    (&["en", "eng"], "English"),
    (&["eo", "epo"], "Esperanto"),
    (&["es", "spa"], "Spanish"),
    (&["et", "est"], "Estonian"),
    (&["eu", "eus", "baq"], "Basque"),
    (&["fa", "fas", "per"], "Persian"),
    (&["fi", "fin"], "Finnish"),
    (&["fil"], "Filipino"),
    (&["fr", "fra", "fre"], "French"),
    (&["ga", "gle"], "Irish"),
    (&["gl", "glg"], "Galician"),
    (&["gu", "guj"], "Gujarati"),
    (&["he", "heb", "iw"], "Hebrew"),
    (&["hi", "hin"], "Hindi"),
    (&["hr", "hrv"], "Croatian"),
    (&["hu", "hun"], "Hungarian"),
    (&["hy", "hye", "arm"], "Armenian"),
    (&["id", "ind"], "Indonesian"),
    (&["is", "isl", "ice"], "Icelandic"),
    (&["it", "ita"], "Italian"),
    (&["ja", "jpn", "jp"], "Japanese"),
    (&["ka", "kat", "geo"], "Georgian"),
    (&["kk", "kaz"], "Kazakh"),
    (&["km", "khm"], "Khmer"),
    (&["kn", "kan"], "Kannada"),
    (&["ko", "kor"], "Korean"),
    (&["ku", "kur"], "Kurdish"),
    (&["la", "lat"], "Latin"),
    (&["lo", "lao"], "Lao"),
    (&["lt", "lit"], "Lithuanian"),
    (&["lv", "lav"], "Latvian"),
    (&["mk", "mkd", "mac"], "Macedonian"),
    (&["ml", "mal"], "Malayalam"),
    (&["mn", "mon"], "Mongolian"),
    (&["mr", "mar"], "Marathi"),
    (&["ms", "msa", "may"], "Malay"),
    (&["my", "mya", "bur"], "Burmese"),
    (&["ne", "nep"], "Nepali"),
    (&["nl", "nld", "dut"], "Dutch"),
    (&["no", "nor", "nob", "nb"], "Norwegian"),
    (&["pa", "pan"], "Punjabi"),
    (&["pl", "pol"], "Polish"),
    (&["pt", "por"], "Portuguese"),
    (&["ro", "ron", "rum"], "Romanian"),
    (&["ru", "rus"], "Russian"),
    (&["si", "sin"], "Sinhala"),
    (&["sk", "slk", "slo"], "Slovak"),
    (&["sl", "slv"], "Slovenian"),
    (&["sq", "sqi", "alb"], "Albanian"),
    (&["sr", "srp"], "Serbian"),
    (&["sv", "swe"], "Swedish"),
    (&["sw", "swa"], "Swahili"),
    (&["ta", "tam"], "Tamil"),
    (&["te", "tel"], "Telugu"),
    (&["th", "tha"], "Thai"),
    (&["tr", "tur"], "Turkish"),
    (&["uk", "ukr"], "Ukrainian"),
    (&["ur", "urd"], "Urdu"),
    (&["uz", "uzb"], "Uzbek"),
    (&["vi", "vie"], "Vietnamese"),
    (&["zh", "zho", "chi", "cmn"], "Chinese"),
];
const REGIONS: &[(&str, &str)] = &[
    ("br", "Brazil"),
    ("pt", "Portugal"),
    ("419", "Latin America"),
    ("la", "Latin America"),
    ("mx", "Mexico"),
    ("hans", "Simplified"),
    ("hant", "Traditional"),
    ("latn", "Latin"),
    ("cyrl", "Cyrillic"),
];

fn known(language: &str) -> Option<&'static (&'static [&'static str], &'static str)> {
    let base = language
        .trim()
        .split(['-', '_', ' ', '('])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();

    NAMES
        .iter()
        .find(|(codes, name)| codes.contains(&base.as_str()) || name.eq_ignore_ascii_case(&base))
}

pub fn language_name(code: &str) -> Option<String> {
    let (_, language) = known(code)?;
    let code = code.trim().to_ascii_lowercase().replace('_', "-");
    let region = code.split_once('-').and_then(|(_, region)| {
        REGIONS
            .iter()
            .find(|(known, _)| *known == region)
            .map(|(_, name)| *name)
    });

    Some(region.map_or_else(
        || (*language).to_owned(),
        |region| format!("{language} ({region})"),
    ))
}

pub fn language_matches(track_language: Option<&str>, preferred: &str) -> bool {
    let Some(track_language) = track_language else {
        return false;
    };

    track_language.eq_ignore_ascii_case(preferred)
        || known(track_language)
            .zip(known(preferred))
            .is_some_and(|((_, track), (_, wanted))| track == wanted)
}

pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    NAMES.iter().map(|(codes, name)| (codes[0], *name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_of_every_length_read_as_words() {
        for (code, expected) in [
            ("ja", "Japanese"),
            ("jpn", "Japanese"),
            ("ENG", "English"),
            ("en-US", "English"),
            ("pt-BR", "Portuguese (Brazil)"),
            ("es_419", "Spanish (Latin America)"),
            ("ger", "German"),
            ("nob", "Norwegian"),
            ("zh-Hans", "Chinese (Simplified)"),
            ("sr-Latn", "Serbian (Latin)"),
            ("gl", "Galician"),
            ("fr-4FRWk5BldbA", "French"),
        ] {
            assert_eq!(language_name(code).as_deref(), Some(expected), "{code}");
        }

        assert_eq!(language_name("und"), None);
        assert_eq!(language_name("xx"), None);
    }

    #[test]
    fn languages_match_across_codes_regions_and_names() {
        assert!(language_matches(Some("jpn"), "ja"));
        assert!(language_matches(Some("en-US"), "eng"));
        assert!(language_matches(Some("ger"), "de"));
        assert!(language_matches(Some("English"), "en"));
        assert!(language_matches(Some("Portuguese (Brazil)"), "pt-BR"));
        assert!(language_matches(Some("tlh"), "TLH"));
        assert!(!language_matches(Some("est"), "es"));
        assert!(!language_matches(Some("und"), "en"));
        assert!(!language_matches(None, "en"));
    }

    #[test]
    fn every_offered_language_knows_its_own_name() {
        for (code, name) in languages() {
            assert_eq!(language_name(code).as_deref(), Some(name));
        }
    }
}
