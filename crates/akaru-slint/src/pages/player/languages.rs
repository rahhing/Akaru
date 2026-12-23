const NAMES: &[(&[&str], &str)] = &[
    (&["ar", "ara"], "Arabic"),
    (&["bg", "bul"], "Bulgarian"),
    (&["bn", "ben"], "Bengali"),
    (&["ca", "cat"], "Catalan"),
    (&["cs", "ces", "cze"], "Czech"),
    (&["da", "dan"], "Danish"),
    (&["de", "deu", "ger"], "German"),
    (&["el", "ell", "gre"], "Greek"),
    (&["en", "eng"], "English"),
    (&["es", "spa"], "Spanish"),
    (&["et", "est"], "Estonian"),
    (&["fa", "fas", "per"], "Persian"),
    (&["fi", "fin"], "Finnish"),
    (&["fil"], "Filipino"),
    (&["fr", "fra", "fre"], "French"),
    (&["he", "heb"], "Hebrew"),
    (&["hi", "hin"], "Hindi"),
    (&["hr", "hrv"], "Croatian"),
    (&["hu", "hun"], "Hungarian"),
    (&["id", "ind"], "Indonesian"),
    (&["it", "ita"], "Italian"),
    (&["ja", "jpn", "jp"], "Japanese"),
    (&["ko", "kor"], "Korean"),
    (&["lt", "lit"], "Lithuanian"),
    (&["lv", "lav"], "Latvian"),
    (&["ms", "msa", "may"], "Malay"),
    (&["nl", "nld", "dut"], "Dutch"),
    (&["no", "nor", "nob", "nb"], "Norwegian"),
    (&["pl", "pol"], "Polish"),
    (&["pt", "por"], "Portuguese"),
    (&["ro", "ron", "rum"], "Romanian"),
    (&["ru", "rus"], "Russian"),
    (&["sk", "slk", "slo"], "Slovak"),
    (&["sl", "slv"], "Slovenian"),
    (&["sv", "swe"], "Swedish"),
    (&["th", "tha"], "Thai"),
    (&["tr", "tur"], "Turkish"),
    (&["uk", "ukr"], "Ukrainian"),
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
];

pub(super) fn name(code: &str) -> Option<String> {
    let code = code.trim().to_ascii_lowercase().replace('_', "-");
    let (base, region) = code
        .split_once('-')
        .map_or((code.as_str(), None), |(base, region)| (base, Some(region)));

    let language = NAMES
        .iter()
        .find(|(codes, _)| codes.contains(&base))
        .map(|(_, name)| *name)?;
    let region = region.and_then(|region| {
        REGIONS
            .iter()
            .find(|(known, _)| *known == region)
            .map(|(_, name)| *name)
    });

    Some(region.map_or_else(
        || language.to_owned(),
        |region| format!("{language} ({region})"),
    ))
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
        ] {
            assert_eq!(name(code).as_deref(), Some(expected), "{code}");
        }

        assert_eq!(name("und"), None);
        assert_eq!(name("xx"), None);
    }
}
