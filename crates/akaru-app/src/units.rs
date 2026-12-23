pub fn count_text(value: usize, one: &str, many: &str) -> String {
    let unit = if value == 1 { one } else { many };

    format!("{value} {unit}")
}

pub fn size_text(bytes: u64) -> String {
    let tenths = |unit: f64| format!("{:.1}", bytes as f64 / unit);

    match bytes {
        999_950_000_000.. => format!("{} TB", tenths(1e12)),
        999_500_000.. => format!("{} GB", tenths(1e9)),
        999_500.. => format!("{:.0} MB", bytes as f64 / 1e6),
        1_000.. => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{bytes} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_use_the_largest_unit_that_fits() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(999), "999 B");
        assert_eq!(size_text(1_500), "2 KB");
        assert_eq!(size_text(999_600), "1 MB");
        assert_eq!(size_text(550_000_000), "550 MB");
        assert_eq!(size_text(999_600_000), "1.0 GB");
        assert_eq!(size_text(2_240_000_000), "2.2 GB");
        assert_eq!(size_text(3_500_000_000_000), "3.5 TB");
    }
}
