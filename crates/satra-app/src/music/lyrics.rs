use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricLine {
    pub at: Option<Duration>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lyrics {
    lines: Vec<LyricLine>,
    timed: Vec<(Duration, usize)>,
}

impl Lyrics {
    pub fn parse(source: &str) -> Self {
        let source = source.trim_start_matches('\u{feff}');
        let mut lines = Vec::new();
        let mut offset = 0i64;

        for input in source.lines() {
            let input = input.trim();
            let mut text = input;
            let mut times = Vec::new();
            let mut metadata = false;

            while let Some((tag, rest)) =
                text.strip_prefix('[').and_then(|line| line.split_once(']'))
            {
                if let Some(time) = timestamp(tag) {
                    times.push(time);
                    text = rest;
                } else if let Some((name, value)) = tag.split_once(':')
                    && !name.is_empty()
                    && name.bytes().all(|byte| byte.is_ascii_alphabetic())
                {
                    if name.eq_ignore_ascii_case("offset")
                        && let Ok(value) = value.trim().parse()
                    {
                        offset = value;
                    }

                    metadata = true;
                    text = rest;
                } else {
                    break;
                }
            }

            let text = text.trim();

            if times.is_empty() {
                if !metadata && !text.is_empty() {
                    lines.push(LyricLine {
                        at: None,
                        text: text.to_owned(),
                    });
                }
            } else {
                lines.extend(times.into_iter().map(|at| LyricLine {
                    at: Some(Duration::from_millis(at)),
                    text: text.to_owned(),
                }));
            }
        }

        for line in &mut lines {
            if let Some(at) = line.at {
                let at = (at.as_millis() as i128 - i128::from(offset))
                    .clamp(0, i128::from(u64::MAX)) as u64;

                line.at = Some(Duration::from_millis(at));
            }
        }

        lines.sort_by_key(|line| line.at.unwrap_or(Duration::MAX));

        let timed = lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| Some((line.at?, index)))
            .collect();

        Self { lines, timed }
    }

    pub fn lines(&self) -> &[LyricLine] {
        &self.lines
    }

    pub fn active_line(&self, position: Duration) -> Option<usize> {
        let end = self.timed.partition_point(|(at, _)| *at <= position);

        end.checked_sub(1).map(|index| self.timed[index].1)
    }
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let (seconds, fraction) = seconds.split_once(['.', ':']).unwrap_or((seconds, ""));
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok()?;

    if seconds >= 60 || fraction.len() > 3 || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let millis = fraction.parse::<u64>().unwrap_or_default() * 10u64.pow(3 - fraction.len() as u32);

    minutes
        .checked_mul(60_000)?
        .checked_add(seconds * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Lyrics;

    #[test]
    fn offsets_duplicate_timestamps_and_out_of_order_lines_follow_the_clock() {
        let lyrics = Lyrics::parse(
            "\u{feff}[ar:Artist]\r\n[00:04.014]Last\r\n[00:02.30][00:03.4]Chorus\r\n[00:03.9]\r\n[offset:+200]",
        );
        let active = |ms| lyrics.active_line(Duration::from_millis(ms));

        assert_eq!(
            lyrics
                .lines()
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            ["Chorus", "Chorus", "", "Last"]
        );
        assert_eq!(active(2099), None);
        assert_eq!(active(2100), Some(0));
        assert_eq!(active(3200), Some(1));
        assert_eq!(active(3700), Some(2));
        assert_eq!(active(3814), Some(3));
        assert_eq!(active(2400), Some(0));
    }

    #[test]
    fn plain_lyrics_keep_their_order_and_have_no_active_line() {
        let lyrics = Lyrics::parse("[ti:Name]\nFirst\n\n[Chorus] Second");

        assert_eq!(lyrics.lines().len(), 2);
        assert_eq!(lyrics.lines()[1].text, "[Chorus] Second");
        assert_eq!(lyrics.active_line(Duration::MAX), None);
    }
}
