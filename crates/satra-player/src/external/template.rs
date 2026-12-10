use crate::media::MediaSource;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("the command template is empty")]
    Empty,
    #[error("the command template has an unterminated quote")]
    UnterminatedQuote,
    #[error("the command template never uses {{url}}")]
    MissingUrl,
}

pub fn split_command_line(line: &str) -> Result<Vec<String>, TemplateError> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = line.chars();

    while let Some(character) = chars.next() {
        match (quote, character) {
            (Some(open), close) if open == close => quote = None,
            (Some('"'), '\\') => {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            }
            (Some(_), other) => current.push(other),
            (None, '"' | '\'') => {
                quote = Some(character);
                in_word = true;
            }
            (None, '\\') => {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                    in_word = true;
                }
            }
            (None, whitespace) if whitespace.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            (None, other) => {
                current.push(other);
                in_word = true;
            }
        }
    }
    if quote.is_some() {
        return Err(TemplateError::UnterminatedQuote);
    }
    if in_word {
        words.push(current);
    }
    if words.is_empty() {
        return Err(TemplateError::Empty);
    }
    Ok(words)
}

pub fn expand_template(template: &str, media: &MediaSource) -> Result<Vec<String>, TemplateError> {
    if !template.contains("{url}") {
        return Err(TemplateError::MissingUrl);
    }

    let start = media
        .start
        .map(|start| format!("{:.3}", start.as_secs_f64()))
        .unwrap_or_else(|| "0".to_owned());
    let title = media.title.clone().unwrap_or_default();
    Ok(split_command_line(template)?
        .into_iter()
        .map(|word| {
            word.replace("{url}", &media.uri)
                .replace("{title}", &title)
                .replace("{start}", &start)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn splits_quotes_and_escapes() {
        let words = split_command_line(r#"/usr/bin/player --title "My Show" 'a b' c\ d"#).unwrap();

        assert_eq!(
            words,
            ["/usr/bin/player", "--title", "My Show", "a b", "c d"]
        );
    }

    #[test]
    fn substitutes_after_splitting_so_urls_stay_one_argument() {
        let media = MediaSource::new("http://host/a b.mkv")
            .with_title("Ep 1")
            .starting_at(Duration::from_secs(90));

        let argv = expand_template("player --start={start} --title={title} {url}", &media).unwrap();

        assert_eq!(
            argv,
            [
                "player",
                "--start=90.000",
                "--title=Ep 1",
                "http://host/a b.mkv"
            ]
        );
    }

    #[test]
    fn rejects_templates_without_a_url_or_with_open_quotes() {
        let media = MediaSource::new("x");

        assert_eq!(
            expand_template("player", &media),
            Err(TemplateError::MissingUrl)
        );
        assert_eq!(
            expand_template("player \"{url}", &media),
            Err(TemplateError::UnterminatedQuote)
        );
        assert_eq!(split_command_line("   "), Err(TemplateError::Empty));
    }
}
