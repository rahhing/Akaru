use regex::Regex;

pub(crate) fn compile(pattern: &str) -> Regex {
    match Regex::new(pattern) {
        Ok(regex) => regex,
        Err(error) => unreachable!("built-in pattern {pattern:?} is invalid: {error}"),
    }
}
