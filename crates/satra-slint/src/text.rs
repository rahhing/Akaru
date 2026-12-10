const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub fn strip_markup(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        push_flowing(&mut text, &rest[..start]);

        let Some(end) = rest[start..].find('>') else {
            rest = &rest[start..];
            break;
        };
        let tag = rest[start + 1..start + end].trim().to_ascii_lowercase();

        if tag.starts_with("br") || tag == "/p" {
            text.push('\n');
        }

        rest = &rest[start + end + 1..];
    }

    push_flowing(&mut text, rest);

    let decoded = text
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&mdash;", "\u{2014}")
        .replace("&ndash;", "\u{2013}")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");

    collapse_blank_lines(&decoded)
}

fn push_flowing(text: &mut String, source: &str) {
    text.extend(source.chars().map(|character| match character {
        '\n' | '\r' => ' ',
        other => other,
    }));
}

fn collapse_blank_lines(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();

    for line in text.lines().map(str::trim) {
        let previous_blank = lines.last().is_some_and(|last| last.is_empty());

        if line.is_empty() && (previous_blank || lines.is_empty()) {
            continue;
        }

        lines.push(line);
    }

    while lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }

    lines.join("\n")
}

pub fn season_line(season: Option<&str>, year: Option<i32>) -> String {
    let season = season.map(capitalize);

    match (season, year) {
        (Some(season), Some(year)) => format!("{season} {year}"),
        (Some(season), None) => season,
        (None, Some(year)) => year.to_string(),
        (None, None) => String::new(),
    }
}

pub fn format_name(format: &str) -> String {
    match format {
        "TV" | "OVA" | "ONA" => format.to_owned(),
        "TV_SHORT" => "TV Short".to_owned(),
        other => capitalize(other),
    }
}

pub fn format_line(season: Option<&str>, year: Option<i32>, format: Option<&str>) -> String {
    let season = season_line(season, year);

    match format.map(format_name) {
        Some(format) if !season.is_empty() => format!("{season} - {format}"),
        Some(format) => format,
        None => season,
    }
}

pub fn score_text(score: u8) -> String {
    format!("{:.1}", f32::from(score) / 10.0)
}

pub fn released_line(next_episode: Option<u32>, episodes: Option<u32>, is_movie: bool) -> String {
    if is_movie {
        return String::new();
    }

    match (next_episode, episodes) {
        (Some(next), _) => {
            let released = next.saturating_sub(1);

            format!("{released} episode{} released", plural(released))
        }
        (None, Some(total)) => format!("{total} total episode{}", plural(total)),
        (None, None) => String::new(),
    }
}

pub fn until(seconds: i64) -> String {
    match seconds.max(0) {
        seconds if seconds >= DAY => counted(seconds / DAY, "day"),
        seconds if seconds >= HOUR => counted(seconds / HOUR, "hour"),
        seconds => counted((seconds / MINUTE).max(1), "minute"),
    }
}

pub fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        seconds if seconds >= DAY => format!("{}d ago", seconds / DAY),
        seconds if seconds >= HOUR => format!("{}h ago", seconds / HOUR),
        seconds => format!("{}m ago", (seconds / MINUTE).max(1)),
    }
}

fn counted(value: i64, unit: &str) -> String {
    let suffix = if value == 1 { "" } else { "s" };

    format!("{value} {unit}{suffix}")
}

fn plural(value: u32) -> &'static str {
    if value == 1 { "" } else { "s" }
}

fn capitalize(word: &str) -> String {
    let lower = word.to_lowercase().replace('_', " ");
    let mut characters = lower.chars();

    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_stripped_and_entities_decoded() {
        let html =
            "First line.<br><br>\n<i>Second</i> &amp; &quot;third&quot;.<br>\n(Source: Somewhere)";

        assert_eq!(
            strip_markup(html),
            "First line.\n\nSecond & \"third\".\n(Source: Somewhere)"
        );
    }

    #[test]
    fn season_and_format_read_like_seanime() {
        assert_eq!(season_line(Some("FALL"), Some(2025)), "Fall 2025");
        assert_eq!(
            format_line(Some("WINTER"), Some(2026), Some("TV_SHORT")),
            "Winter 2026 - TV Short"
        );
        assert_eq!(format_line(None, None, Some("MOVIE")), "Movie");
    }

    #[test]
    fn episode_lines_count_released_or_total_episodes() {
        assert_eq!(
            released_line(Some(6), Some(12), false),
            "5 episodes released"
        );
        assert_eq!(released_line(Some(2), None, false), "1 episode released");
        assert_eq!(released_line(None, Some(1), false), "1 total episode");
        assert_eq!(released_line(None, Some(1), true), "");
    }

    #[test]
    fn relative_times_round_down_to_the_largest_unit() {
        assert_eq!(until(3 * DAY + 5 * HOUR), "3 days");
        assert_eq!(until(HOUR), "1 hour");
        assert_eq!(until(10), "1 minute");
        assert_eq!(ago(5 * HOUR + 59 * MINUTE), "5h ago");
        assert_eq!(ago(2 * DAY), "2d ago");
    }

    #[test]
    fn scores_have_one_decimal() {
        assert_eq!(score_text(79), "7.9");
        assert_eq!(score_text(80), "8.0");
    }
}
