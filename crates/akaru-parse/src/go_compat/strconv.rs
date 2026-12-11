#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParseIntError {
    Syntax,
    Range { clamped: i64 },
}

const FAST_PATH_MAX_LEN: usize = 18;

pub(crate) fn atoi(text: &str) -> Result<i64, ParseIntError> {
    if (1..=FAST_PATH_MAX_LEN).contains(&text.len()) {
        return atoi_fast(text);
    }

    parse_int(text, 10)
}

pub(crate) fn is_atoi(text: &str) -> bool {
    atoi(text).is_ok()
}

pub(crate) fn atoi_ignoring_error(text: &str) -> i64 {
    match atoi(text) {
        Ok(value) | Err(ParseIntError::Range { clamped: value }) => value,
        Err(ParseIntError::Syntax) => 0,
    }
}

pub(crate) fn parse_int(text: &str, radix: u32) -> Result<i64, ParseIntError> {
    let (negative, magnitude_text) = split_sign(text);
    let magnitude = parse_uint(magnitude_text, radix);

    match magnitude {
        Err(UintError::Syntax) => Err(ParseIntError::Syntax),
        Err(UintError::Range) => Err(range_error(negative)),
        Ok(value) => signed_value(negative, value),
    }
}

fn atoi_fast(text: &str) -> Result<i64, ParseIntError> {
    let (negative, digits) = split_sign(text);

    if digits.is_empty() {
        return Err(ParseIntError::Syntax);
    }

    let mut value: i64 = 0;

    for byte in digits.bytes() {
        let digit = byte.wrapping_sub(b'0');

        if digit > 9 {
            return Err(ParseIntError::Syntax);
        }
        value = value * 10 + i64::from(digit);
    }

    Ok(if negative { -value } else { value })
}

fn split_sign(text: &str) -> (bool, &str) {
    match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    }
}

enum UintError {
    Syntax,
    Range,
}

fn parse_uint(text: &str, radix: u32) -> Result<u64, UintError> {
    if text.is_empty() {
        return Err(UintError::Syntax);
    }

    let radix = u64::from(radix);
    let cutoff = u64::MAX / radix + 1;
    let mut value: u64 = 0;

    for byte in text.bytes() {
        let digit = digit_value(byte).ok_or(UintError::Syntax)?;

        if digit >= radix {
            return Err(UintError::Syntax);
        }
        if value >= cutoff {
            return Err(UintError::Range);
        }
        value *= radix;
        value = value.checked_add(digit).ok_or(UintError::Range)?;
    }

    Ok(value)
}

fn digit_value(byte: u8) -> Option<u64> {
    let lower = byte | 0x20;
    match byte {
        b'0'..=b'9' => Some(u64::from(byte - b'0')),
        _ if lower.is_ascii_lowercase() => Some(u64::from(lower - b'a') + 10),
        _ => None,
    }
}

fn signed_value(negative: bool, magnitude: u64) -> Result<i64, ParseIntError> {
    let limit = 1u64 << 63;
    match (negative, magnitude) {
        (false, value) if value >= limit => Err(range_error(false)),
        (true, value) if value > limit => Err(range_error(true)),
        (true, value) => Ok((value as i64).wrapping_neg()),
        (false, value) => Ok(value as i64),
    }
}

fn range_error(negative: bool) -> ParseIntError {
    ParseIntError::Range {
        clamped: if negative { i64::MIN } else { i64::MAX },
    }
}

pub(crate) fn float_to_int(value: f64) -> i64 {
    const LOWER: f64 = -9_223_372_036_854_775_808.0;
    const UPPER: f64 = 9_223_372_036_854_775_808.0;

    if value.is_nan() || !(LOWER..UPPER).contains(&value) {
        return i64::MIN;
    }

    value.trunc() as i64
}
