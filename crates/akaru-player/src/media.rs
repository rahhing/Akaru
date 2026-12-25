use std::time::Duration;

use crate::{markers::Marker, profile::IN_PIECES, tracks::TrackPlan};

#[derive(Clone, Debug, PartialEq)]
pub struct ExternalSubtitle {
    pub uri: String,
    pub title: Option<String>,
    pub language: Option<String>,
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaSource {
    pub uri: String,
    pub title: Option<String>,
    pub start: Option<Duration>,
    pub http_headers: Vec<(String, String)>,
    pub external_subtitles: Vec<ExternalSubtitle>,
    pub markers: Vec<Marker>,
    pub file_options: Vec<(String, String)>,
    pub tracks: Option<Box<TrackPlan>>,
}

impl MediaSource {
    pub fn new(uri: impl Into<String>) -> Self {
        Self {
            uri: uri.into(),
            title: None,
            start: None,
            http_headers: Vec::new(),
            external_subtitles: Vec::new(),
            markers: Vec::new(),
            file_options: Vec::new(),
            tracks: None,
        }
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn starting_at(mut self, start: Duration) -> Self {
        self.start = Some(start);
        self
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.http_headers.push((name.into(), value.into()));
        self
    }

    pub fn with_separate_audio(mut self, audio: &str) -> Self {
        self.uri = format!(
            "edl://!no_chapters;%{}%{};!new_stream;!no_chapters;%{}%{}",
            self.uri.len(),
            self.uri,
            audio.len(),
            audio
        );
        self
    }

    pub fn with_subtitle(mut self, subtitle: ExternalSubtitle) -> Self {
        self.external_subtitles.push(subtitle);
        self
    }

    pub fn with_tracks(mut self, plan: TrackPlan) -> Self {
        self.tracks = Some(Box::new(plan));
        self
    }

    pub fn with_markers(mut self, markers: Vec<Marker>) -> Self {
        self.markers = markers;
        self
    }

    pub fn without_end(mut self) -> Self {
        self.file_options
            .push((IN_PIECES.to_owned(), String::new()));
        self
    }

    pub(crate) fn per_file_options(&self) -> Vec<(String, String)> {
        let mut options = Vec::new();

        if let Some(start) = self.start {
            options.push(("start".to_owned(), format!("{:.3}", start.as_secs_f64())));
        }
        if let Some(title) = &self.title {
            options.push(("force-media-title".to_owned(), title.clone()));
        }
        if !self.http_headers.is_empty() {
            let fields = self
                .http_headers
                .iter()
                .map(|(name, value)| {
                    format!("{name}: {value}")
                        .replace('\\', "\\\\")
                        .replace(',', "\\,")
                })
                .collect::<Vec<_>>()
                .join(",");

            options.push(("http-header-fields".to_owned(), fields));
        }
        if let Some(plan) = &self.tracks {
            options.extend(plan.first_guess());
        }
        options.extend(self.file_options.iter().cloned());
        options
    }

    pub(crate) fn loadfile_args(&self, mode: LoadMode) -> Vec<String> {
        let mut args = vec![
            "loadfile".to_owned(),
            self.uri.clone(),
            mode.as_mpv().to_owned(),
            "-1".to_owned(),
        ];
        let options = encode_key_value_list(&self.per_file_options());

        if !options.is_empty() {
            args.push(options);
        }
        args
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadMode {
    Replace,
    Append,
    AppendPlay,
}

impl LoadMode {
    fn as_mpv(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Append => "append",
            Self::AppendPlay => "append-play",
        }
    }
}

pub(crate) fn encode_key_value_list(options: &[(String, String)]) -> String {
    options
        .iter()
        .map(|(key, value)| format!("{key}=%{}%{value}", value.len()))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_streams_keep_delimiters_inside_the_addresses() {
        let media = MediaSource::new("a;b,c").with_separate_audio("d;é");

        assert_eq!(
            media.uri,
            "edl://!no_chapters;%5%a;b,c;!new_stream;!no_chapters;%4%d;é"
        );
    }

    #[test]
    fn encodes_values_with_length_prefixes() {
        let encoded = encode_key_value_list(&[
            ("start".into(), "12.500".into()),
            ("title".into(), "a,b=c".into()),
        ]);

        assert_eq!(encoded, "start=%6%12.500,title=%5%a,b=c");
    }

    #[test]
    fn length_prefix_counts_bytes() {
        let encoded = encode_key_value_list(&[("force-media-title".into(), "進撃".into())]);

        assert_eq!(encoded, "force-media-title=%6%進撃");
    }

    #[test]
    fn loadfile_carries_start_title_and_escaped_headers() {
        let source = MediaSource::new("https://example.invalid/stream?token=a,b")
            .with_title("Episode 1")
            .starting_at(Duration::from_millis(90_250))
            .with_header("X-Plex-Token", "abc,def");

        let args = source.loadfile_args(LoadMode::Replace);

        assert_eq!(
            args[..4],
            [
                "loadfile",
                "https://example.invalid/stream?token=a,b",
                "replace",
                "-1"
            ]
        );
        assert_eq!(
            args[4],
            "start=%6%90.250,force-media-title=%9%Episode 1,http-header-fields=%22%X-Plex-Token: abc\\,def"
        );
    }

    #[test]
    fn a_stream_without_an_end_is_not_asked_for_in_pieces() {
        let channel = MediaSource::new("https://example.invalid/channel.ts").without_end();
        let args = channel.loadfile_args(LoadMode::Replace);

        assert_eq!(args[4], "stream-lavf-o=%0%");
    }
}
