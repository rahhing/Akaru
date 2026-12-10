pub(crate) fn byte_suffix(text: &str, start: usize) -> String {
    match text.as_bytes().get(start..) {
        Some(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        None => String::new(),
    }
}

pub(crate) fn byte_prefix(text: &str, end: usize) -> String {
    match text.as_bytes().get(..end) {
        Some(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        None => text.to_owned(),
    }
}

pub(crate) fn rune_count(text: &str) -> usize {
    text.chars().count()
}
