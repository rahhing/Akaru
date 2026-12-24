use std::error::Error;

pub use akaru_app::{count_text as count, size_text as size};
use slint::{ModelRc, SharedString, VecModel};

pub const OWN_FOLDER: &str = "Akaru’s folder";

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

pub fn one_paragraph(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn facts(parts: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

pub fn joined<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn place_in_show(season: Option<u32>, episode: Option<u32>) -> String {
    let season = season.map(|number| match number {
        0 => "Specials".to_owned(),
        number => format!("Season {number}"),
    });
    let episode = episode.map(|number| format!("Episode {number}"));

    joined([season.as_deref(), episode.as_deref()])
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
        "TV_SHORT" => "TV short".to_owned(),
        other => capitalize(other),
    }
}

pub fn format_line(season: Option<&str>, year: Option<i32>, format: Option<&str>) -> String {
    let season = season_line(season, year);

    match format.map(format_name) {
        Some(format) if !season.is_empty() => format!("{season} · {format}"),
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

pub fn length(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

pub fn sentence_start(text: &str) -> String {
    let mut characters = text.trim().chars();

    characters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(characters)
        .collect()
}

pub fn sentence(text: &str) -> String {
    let mut sentence = sentence_start(text);

    if !sentence.is_empty() && !sentence.ends_with(['.', '?', '!', '…', ':']) {
        sentence.push('.');
    }

    sentence
}

pub fn explain(error: &(impl Error + ?Sized)) -> String {
    tracing::warn!(?error, "error shown to the user");

    sentence(&error.to_string())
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
    fn a_story_flows_in_one_paragraph() {
        assert_eq!(
            one_paragraph("The clan has fallen.\n\nMaomao returns home.\n(Source: Press)"),
            "The clan has fallen. Maomao returns home. (Source: Press)"
        );
        assert_eq!(one_paragraph("  \n "), "");
    }

    #[test]
    fn season_and_format_read_naturally() {
        assert_eq!(season_line(Some("FALL"), Some(2025)), "Fall 2025");
        assert_eq!(
            format_line(Some("WINTER"), Some(2026), Some("TV_SHORT")),
            "Winter 2026 · TV short"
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
    fn counts_use_one_word_for_one_and_another_for_the_rest() {
        assert_eq!(count(0, "library", "libraries"), "0 libraries");
        assert_eq!(count(1, "library", "libraries"), "1 library");
        assert_eq!(count(2, "library", "libraries"), "2 libraries");
    }

    #[test]
    fn lengths_leave_out_what_is_zero() {
        assert_eq!(length(0), "0m");
        assert_eq!(length(24), "24m");
        assert_eq!(length(60), "1h");
        assert_eq!(length(108), "1h 48m");
    }

    #[test]
    fn errors_read_as_whole_sentences() {
        let error = std::io::Error::other("the folder is gone. Choose another one");

        assert_eq!(explain(&error), "The folder is gone. Choose another one.");
        assert_eq!(sentence("Still loading…"), "Still loading…");
        assert_eq!(sentence("Try again."), "Try again.");
        assert_eq!(sentence(""), "");
    }

    #[test]
    fn a_place_in_a_show_leaves_out_what_is_unknown() {
        assert_eq!(place_in_show(Some(2), Some(3)), "Season 2 · Episode 3");
        assert_eq!(place_in_show(Some(0), Some(1)), "Specials · Episode 1");
        assert_eq!(place_in_show(None, Some(4)), "Episode 4");
        assert_eq!(place_in_show(None, None), "");
    }

    #[test]
    fn scores_have_one_decimal() {
        assert_eq!(score_text(79), "7.9");
        assert_eq!(score_text(80), "8.0");
    }
}
