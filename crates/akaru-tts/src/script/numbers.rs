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

pub(super) fn count(value: u64) -> String {
    let mut words = Vec::new();

    cardinal(value, &mut words);
    words.join(" ")
}

pub(super) fn place(value: u64) -> String {
    let words = count(value);

    match words.rsplit_once(' ') {
        Some((head, last)) => format!("{head} {}", ordinal(last)),
        None => ordinal(&words),
    }
}

pub(super) fn year(value: u64) -> String {
    let (century, rest) = (value / 100, value % 100);

    match (century, rest) {
        (20, 0..=9) | (10, 0..=9) => count(value),
        (_, 0) => format!("{} hundred", count(century)),
        (_, 1..=9) => format!("{} oh {}", count(century), count(rest)),
        _ => format!("{} {}", count(century), count(rest)),
    }
}

pub(super) fn roman(text: &str) -> Option<u64> {
    let digit = |c| {
        Some(match c {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            _ => return None,
        })
    };
    let digits = text.chars().map(digit).collect::<Option<Vec<u64>>>()?;
    let value = digits.iter().enumerate().fold(0i64, |sum, (i, &digit)| {
        if digits.get(i + 1).is_some_and(|next| *next > digit) {
            sum - digit as i64
        } else {
            sum + digit as i64
        }
    });
    let value = u64::try_from(value).ok().filter(|value| *value > 0)?;

    (write_roman(value) == text).then_some(value)
}

fn write_roman(mut value: u64) -> String {
    let mut text = String::new();

    for (amount, symbol) in [
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while value >= amount {
            text.push_str(symbol);
            value -= amount;
        }
    }
    text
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

pub(crate) fn expand(text: &str) -> String {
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
    use super::{expand, place, roman, year};

    #[test]
    fn reads_years_places_and_only_well_formed_roman_numerals() {
        assert_eq!(year(1847), "eighteen forty seven");
        assert_eq!(year(1905), "nineteen oh five");
        assert_eq!(year(1900), "nineteen hundred");
        assert_eq!(year(2004), "two thousand four");
        assert_eq!(year(2021), "twenty twenty one");
        assert_eq!(place(8), "eighth");
        assert_eq!(place(21), "twenty first");
        assert_eq!(roman("XIV"), Some(14));
        assert_eq!(roman("VIII"), Some(8));
        assert_eq!(roman("IIX"), None);
        assert_eq!(roman("MILD"), None);
    }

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
