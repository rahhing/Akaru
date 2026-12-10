use std::{ffi::OsString, path::PathBuf, time::Duration};

use satra_player::{
    display::HdrMode,
    markers::{Marker, MarkerKind},
};
use satra_present::PresenterPreference;

#[derive(Debug, thiserror::Error)]
pub enum UsageError {
    #[error(
        "usage: satra-player-spike <media> [--seconds N] [--screenshot PATH] [--silent] [--fullscreen] [--probe-wayland] [--gl-underlay] [--hdr auto|on|off] [--intro START-END]"
    )]
    MissingMedia,
    #[error("{flag} needs a value")]
    MissingValue { flag: &'static str },
    #[error("{value} is not a valid number of seconds")]
    InvalidSeconds { value: String },
    #[error("{value} is not a valid START-END range in seconds")]
    InvalidRange { value: String },
    #[error("{0} is not a valid HDR mode")]
    InvalidHdrMode(String),
    #[error("unknown argument {0}")]
    UnknownArgument(String),
}

#[derive(Clone, Debug)]
pub struct Options {
    pub media: PathBuf,
    pub seconds: Option<f64>,
    pub screenshot: Option<PathBuf>,
    pub silent: bool,
    pub fullscreen: bool,
    pub probe_wayland: bool,
    pub presenter: PresenterPreference,
    pub hdr: HdrMode,
    pub markers: Vec<Marker>,
}

fn value(
    arguments: &mut impl Iterator<Item = OsString>,
    flag: &'static str,
) -> Result<String, UsageError> {
    arguments
        .next()
        .map(|value| value.to_string_lossy().into_owned())
        .ok_or(UsageError::MissingValue { flag })
}

fn seconds(text: &str) -> Option<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
}

impl Options {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let mut options = Self {
            media: PathBuf::new(),
            seconds: None,
            screenshot: None,
            silent: false,
            fullscreen: false,
            probe_wayland: false,
            presenter: PresenterPreference::Auto,
            hdr: HdrMode::Auto,
            markers: Vec::new(),
        };
        let mut media = None;
        let mut arguments = arguments.into_iter();

        while let Some(argument) = arguments.next() {
            match argument.to_string_lossy().as_ref() {
                "--seconds" => {
                    let text = value(&mut arguments, "--seconds")?;

                    options.seconds =
                        Some(seconds(&text).ok_or(UsageError::InvalidSeconds { value: text })?);
                }
                "--screenshot" => {
                    options.screenshot = Some(PathBuf::from(value(&mut arguments, "--screenshot")?))
                }
                "--silent" => options.silent = true,
                "--fullscreen" => options.fullscreen = true,
                "--probe-wayland" => options.probe_wayland = true,
                "--gl-underlay" => options.presenter = PresenterPreference::OpenGl,
                "--hdr" => {
                    let mode = value(&mut arguments, "--hdr")?;

                    options.hdr = match mode.as_str() {
                        "auto" => HdrMode::Auto,
                        "on" => HdrMode::On,
                        "off" => HdrMode::Off,
                        _ => return Err(UsageError::InvalidHdrMode(mode)),
                    };
                }
                "--intro" => {
                    let text = value(&mut arguments, "--intro")?;
                    let range = text
                        .split_once('-')
                        .and_then(|(start, end)| Some((seconds(start)?, seconds(end)?)));

                    let (start, end) = range
                        .filter(|(start, end)| end > start)
                        .ok_or(UsageError::InvalidRange { value: text })?;

                    options.markers.push(Marker::new(
                        MarkerKind::Intro,
                        Duration::from_secs_f64(start),
                        Duration::from_secs_f64(end),
                    ));
                }
                flag if flag.starts_with("--") => {
                    return Err(UsageError::UnknownArgument(flag.to_owned()));
                }
                _ if media.is_none() => media = Some(PathBuf::from(argument)),
                other => return Err(UsageError::UnknownArgument(other.to_owned())),
            }
        }
        options.media = media.ok_or(UsageError::MissingMedia)?;
        if options.screenshot.is_some() {
            options.presenter = PresenterPreference::OpenGl;
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Options, UsageError> {
        Options::parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn parses_flags_and_an_intro_range() {
        let options =
            parse(&["clip.mkv", "--seconds", "8", "--silent", "--intro", "1.5-4"]).unwrap();

        assert_eq!(options.media, PathBuf::from("clip.mkv"));
        assert_eq!(options.seconds, Some(8.0));
        assert!(options.silent);
        assert_eq!(options.markers[0].start, Duration::from_millis(1500));
    }

    #[test]
    fn rejects_missing_media_and_bad_values() {
        assert!(matches!(parse(&[]), Err(UsageError::MissingMedia)));
        assert!(matches!(
            parse(&["a", "--seconds", "x"]),
            Err(UsageError::InvalidSeconds { .. })
        ));
        assert!(matches!(
            parse(&["a", "--intro", "5-2"]),
            Err(UsageError::InvalidRange { .. })
        ));
        assert!(matches!(
            parse(&["a", "--nope"]),
            Err(UsageError::UnknownArgument(_))
        ));
    }
}
