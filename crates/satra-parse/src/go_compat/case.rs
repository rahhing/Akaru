pub(crate) fn to_upper(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_uppercase();
    }

    text.chars().map(upper_char).collect()
}

pub(crate) fn to_lower(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }

    text.chars().map(lower_char).collect()
}

fn upper_char(character: char) -> char {
    let mut mapping = character.to_uppercase();
    match (mapping.next(), mapping.next()) {
        (Some(single), None) => single,
        _ => titlecase_of_iota_subscript(character).unwrap_or(character),
    }
}

fn lower_char(character: char) -> char {
    const CAPITAL_I_WITH_DOT_ABOVE: char = '\u{130}';

    if character == CAPITAL_I_WITH_DOT_ABOVE {
        return 'i';
    }

    let mut mapping = character.to_lowercase();
    match (mapping.next(), mapping.next()) {
        (Some(single), None) => single,
        _ => character,
    }
}

fn titlecase_of_iota_subscript(character: char) -> Option<char> {
    const TITLECASE_OFFSET: u32 = 8;

    let code = u32::from(character);
    let mapped = match code {
        0x1F80..=0x1F87 | 0x1F90..=0x1F97 | 0x1FA0..=0x1FA7 => code + TITLECASE_OFFSET,
        0x1FB3 => 0x1FBC,
        0x1FC3 => 0x1FCC,
        0x1FF3 => 0x1FFC,
        _ => return None,
    };

    char::from_u32(mapped)
}
