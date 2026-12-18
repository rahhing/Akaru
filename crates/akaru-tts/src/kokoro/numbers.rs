const SMALL: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

fn cardinal(value: u64, words: &mut Vec<&str>) {
    if value < 20 {
        words.push(SMALL[value as usize]);
        return;
    }
    if value < 100 {
        words.push(TENS[(value / 10) as usize]);
        if !value.is_multiple_of(10) {
            words.push(SMALL[(value % 10) as usize]);
        }
        return;
    }
    for (divisor, scale) in [
        (1_000_000_000_000_000_000, "quintillion"),
        (1_000_000_000_000_000, "quadrillion"),
        (1_000_000_000_000, "trillion"),
        (1_000_000_000, "billion"),
        (1_000_000, "million"),
        (1_000, "thousand"),
        (100, "hundred"),
    ] {
        if value >= divisor {
            cardinal(value / divisor, words);
            words.push(scale);
            if !value.is_multiple_of(divisor) {
                cardinal(value % divisor, words);
            }
            return;
        }
    }
}

fn digits(text: &str, words: &mut Vec<&str>) {
    for digit in text.bytes().filter(u8::is_ascii_digit) {
        words.push(SMALL[(digit - b'0') as usize]);
    }
}

fn ordinal(cardinal: &str) -> String {
    match cardinal {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        word if word.ends_with('y') => format!("{}ieth", word.trim_end_matches('y')),
        word => format!("{word}th"),
    }
}

pub(super) fn expand(text: &str) -> String {
    let mut words = Vec::new();
    let number = text.trim_start_matches('-').replace(',', "");
    let suffix = number.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');

    let number = &number[..number.len() - suffix.len()];
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));

    if text.starts_with('-') {
        words.push("minus");
    }
    match whole.parse::<u64>() {
        Ok(value) if !whole.starts_with('0') || whole == "0" => cardinal(value, &mut words),
        _ => digits(whole, &mut words),
    }
    if !fraction.is_empty() {
        words.push("point");
        digits(fraction, &mut words);
    }

    let last;

    if matches!(suffix, "st" | "nd" | "rd" | "th")
        && let Some(word) = words.last_mut()
    {
        last = ordinal(word);
        *word = &last;
    }
    if suffix == "%" {
        words.push("percent");
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::expand;

    #[test]
    fn normalizes_cardinals_ordinals_percentages_and_leading_zeroes() {
        assert_eq!(expand("1,042"), "one thousand forty two");
        assert_eq!(expand("23rd"), "twenty third");
        assert_eq!(expand("40th"), "fortieth");
        assert_eq!(expand("-0.05%"), "minus zero point zero five percent");
        assert_eq!(expand("007"), "zero zero seven");
        assert_eq!(expand("9".repeat(24).as_str()), vec!["nine"; 24].join(" "));
    }
}
