use std::sync::atomic::{AtomicBool, Ordering};

use crate::output_rest::OutputRestLimits;

const MEDIA_CODEC: &str = "mediacodec";

static SILENT: AtomicBool = AtomicBool::new(false);

pub fn play_silently() {
    SILENT.store(true, Ordering::Relaxed);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoOutput {
    Disabled,
    Null,
    RenderApi,
    Named(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioOutput {
    Disabled,
    Null,
    Auto,
    Named(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HardwareDecoding {
    Off,
    AutoSafe,
    AutoCopy,
    Named(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Verbose,
}

impl LogLevel {
    pub fn as_mpv(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Verbose => "v",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheProfile {
    pub demuxer_max_bytes: u64,
    pub demuxer_back_bytes: u64,
    pub readahead_seconds: u32,
    pub refill_below_seconds: Option<u32>,
    pub piece_bytes: Option<u64>,
}

impl CacheProfile {
    pub const IN_BURSTS: Self = Self {
        demuxer_max_bytes: 128 * 1024 * 1024,
        demuxer_back_bytes: 24 * 1024 * 1024,
        readahead_seconds: 150,
        refill_below_seconds: Some(60),
        piece_bytes: Some(1024 * 1024),
    };
    pub const STREAMING: Self = Self {
        demuxer_max_bytes: 150 * 1024 * 1024,
        demuxer_back_bytes: 50 * 1024 * 1024,
        readahead_seconds: 60,
        refill_below_seconds: None,
        piece_bytes: None,
    };
    pub const MINIMAL: Self = Self {
        demuxer_max_bytes: 8 * 1024 * 1024,
        demuxer_back_bytes: 0,
        readahead_seconds: 2,
        refill_below_seconds: None,
        piece_bytes: None,
    };
    pub const PREVIEW: Self = Self {
        demuxer_max_bytes: 2 * 1024 * 1024,
        demuxer_back_bytes: 0,
        readahead_seconds: 0,
        refill_below_seconds: None,
        piece_bytes: None,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartupProfile {
    pub name: &'static str,
    pub video_output: VideoOutput,
    pub audio_output: AudioOutput,
    pub hardware_decoding: HardwareDecoding,
    pub cache: CacheProfile,
    pub log_level: LogLevel,
    pub precise_seeks: bool,
    pub start_paused: bool,
    pub output_rest: Option<OutputRestLimits>,
    pub extra: Vec<(String, String)>,
}

pub(crate) const KEEP_OUTPUT_AWAKE: &str = "audio-stream-silence";

pub const COMMON_OPTIONS: &[(&str, &str)] = &[
    ("ytdl", "no"),
    ("config", "no"),
    ("load-scripts", "no"),
    ("terminal", "no"),
    ("input-default-bindings", "no"),
    ("input-vo-keyboard", "no"),
    ("osc", "no"),
    ("idle", "yes"),
    ("keep-open", "yes"),
    ("audio-fallback-to-null", "yes"),
    ("screenshot-format", "png"),
];

pub const NOT_IN_EVERY_MPV: &[&str] = &["osc", "ytdl", IN_PIECES_WITH_CURL];
pub(crate) const IN_PIECES: &str = "stream-lavf-o";
const IN_PIECES_WITH_CURL: &str = "curl-max-request-size";

impl StartupProfile {
    pub fn headless() -> Self {
        Self {
            name: "headless",
            video_output: VideoOutput::Null,
            audio_output: AudioOutput::Null,
            hardware_decoding: HardwareDecoding::Off,
            cache: CacheProfile::MINIMAL,
            log_level: LogLevel::Info,
            precise_seeks: true,
            start_paused: false,
            output_rest: None,
            extra: Vec::new(),
        }
    }

    pub fn render_api() -> Self {
        Self {
            name: "render-api",
            video_output: VideoOutput::RenderApi,
            audio_output: AudioOutput::Auto,
            hardware_decoding: HardwareDecoding::AutoSafe,
            cache: CacheProfile::STREAMING,
            log_level: LogLevel::Info,
            precise_seeks: true,
            start_paused: false,
            output_rest: Some(OutputRestLimits::default()),
            extra: vec![("video-timing-offset".into(), "0".into())],
        }
    }

    pub fn surface_view() -> Self {
        Self {
            name: "surface-view",
            video_output: VideoOutput::Null,
            hardware_decoding: HardwareDecoding::Named(format!("{MEDIA_CODEC},{MEDIA_CODEC}-copy")),
            output_rest: None,
            extra: vec![
                ("profile".into(), "fast".into()),
                ("dither".into(), "fruit".into()),
                ("gpu-context".into(), "android".into()),
                ("opengl-es".into(), "yes".into()),
            ],
            ..Self::render_api()
        }
    }

    pub fn avfoundation_layer() -> Self {
        Self {
            name: "avfoundation-layer",
            video_output: VideoOutput::Named("avfoundation".into()),
            output_rest: None,
            extra: [
                ("avfoundation-presentation", "host"),
                ("avfoundation-composite-osd", "no"),
                ("sub-use-margins", "no"),
                ("video-rotate", "no"),
            ]
            .map(|(name, value)| (name.into(), value.into()))
            .into(),
            ..Self::render_api()
        }
    }

    pub fn audio_only() -> Self {
        Self {
            name: "audio-only",
            video_output: VideoOutput::Disabled,
            audio_output: AudioOutput::Auto,
            hardware_decoding: HardwareDecoding::Off,
            cache: CacheProfile::STREAMING,
            log_level: LogLevel::Info,
            precise_seeks: true,
            start_paused: false,
            output_rest: None,
            extra: vec![
                ("force-window".into(), "no".into()),
                ("audio-display".into(), "no".into()),
                ("gapless-audio".into(), "weak".into()),
                ("prefetch-playlist".into(), "yes".into()),
            ],
        }
    }

    pub fn thumbnail() -> Self {
        Self {
            name: "thumbnail",
            video_output: VideoOutput::RenderApi,
            audio_output: AudioOutput::Disabled,
            hardware_decoding: HardwareDecoding::Off,
            cache: CacheProfile::PREVIEW,
            log_level: LogLevel::Warn,
            precise_seeks: false,
            start_paused: true,
            output_rest: None,
            extra: vec![
                ("sid".into(), "no".into()),
                ("cache".into(), "no".into()),
                ("sub-auto".into(), "no".into()),
                ("audio-file-auto".into(), "no".into()),
                ("vd-lavc-skiploopfilter".into(), "all".into()),
                ("vd-lavc-fast".into(), "yes".into()),
            ],
        }
    }

    pub fn decoding_in_software(self) -> Self {
        Self {
            hardware_decoding: HardwareDecoding::Off,
            ..self
        }
    }

    pub(crate) fn may_wait_for_a_decoder(&self) -> bool {
        matches!(&self.hardware_decoding, HardwareDecoding::Named(names) if names.contains(MEDIA_CODEC))
    }

    pub fn with_subtitles_sized_by_the_film(self) -> Self {
        self.with_option("sub-scale-with-window", "no")
    }

    pub fn with_option(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra.push((name.into(), value.into()));
        self
    }

    pub(crate) fn plays_aloud(&self) -> bool {
        !matches!(self.audio_output, AudioOutput::Disabled | AudioOutput::Null)
            && !SILENT.load(Ordering::Relaxed)
    }

    pub fn options(&self) -> Vec<(String, String)> {
        let mut options: Vec<(String, String)> = COMMON_OPTIONS
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();

        match &self.video_output {
            VideoOutput::Disabled => {
                options.push(("vid".into(), "no".into()));
                options.push(("vo".into(), "null".into()));
            }
            VideoOutput::Null => options.push(("vo".into(), "null".into())),
            VideoOutput::RenderApi => options.push(("vo".into(), "libmpv".into())),
            VideoOutput::Named(name) => options.push(("vo".into(), name.clone())),
        }
        match &self.audio_output {
            AudioOutput::Disabled => options.push(("aid".into(), "no".into())),
            _ if SILENT.load(Ordering::Relaxed) => options.push(("ao".into(), "null".into())),
            AudioOutput::Null => options.push(("ao".into(), "null".into())),
            AudioOutput::Auto => {}
            AudioOutput::Named(name) => options.push(("ao".into(), name.clone())),
        }

        let hwdec = match &self.hardware_decoding {
            HardwareDecoding::Off => "no",
            HardwareDecoding::AutoSafe => "auto-safe",
            HardwareDecoding::AutoCopy => "auto-copy",
            HardwareDecoding::Named(name) => name.as_str(),
        };

        options.push(("hwdec".into(), hwdec.into()));
        options.push((
            "demuxer-max-bytes".into(),
            self.cache.demuxer_max_bytes.to_string(),
        ));
        options.push((
            "demuxer-max-back-bytes".into(),
            self.cache.demuxer_back_bytes.to_string(),
        ));
        options.push((
            "demuxer-readahead-secs".into(),
            self.cache.readahead_seconds.to_string(),
        ));

        if let Some(left) = self.cache.refill_below_seconds {
            options.push((
                "cache-secs".into(),
                self.cache.readahead_seconds.to_string(),
            ));
            options.push(("demuxer-hysteresis-secs".into(), left.to_string()));
        }
        if let Some(bytes) = self.cache.piece_bytes {
            options.push((
                IN_PIECES.into(),
                format!("multiple_requests=1,request_size={bytes}"),
            ));
            options.push((IN_PIECES_WITH_CURL.into(), bytes.to_string()));
        }

        options.push((
            "hr-seek".into(),
            if self.precise_seeks { "yes" } else { "no" }.into(),
        ));
        options.push((
            "pause".into(),
            if self.start_paused { "yes" } else { "no" }.into(),
        ));
        if self.output_rest.is_some() {
            options.push((KEEP_OUTPUT_AWAKE.into(), "yes".into()));
        }
        options.extend(self.extra.iter().cloned());
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(options: &'a [(String, String)], name: &str) -> Option<&'a str> {
        options
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn every_profile_disables_ytdl_and_keeps_files_open() {
        for profile in [
            StartupProfile::headless(),
            StartupProfile::render_api(),
            StartupProfile::surface_view(),
            StartupProfile::avfoundation_layer(),
            StartupProfile::audio_only(),
            StartupProfile::thumbnail(),
        ] {
            let options = profile.options();

            assert_eq!(value(&options, "ytdl"), Some("no"), "{}", profile.name);
            assert_eq!(
                value(&options, "keep-open"),
                Some("yes"),
                "{}",
                profile.name
            );
            assert_eq!(
                value(&options, "audio-fallback-to-null"),
                Some("yes"),
                "{}",
                profile.name
            );
            assert_eq!(
                value(&options, "input-default-bindings"),
                Some("no"),
                "{}",
                profile.name
            );
        }
    }

    #[test]
    fn render_api_profile_never_blocks_the_render_thread() {
        let options = StartupProfile::render_api().options();

        assert_eq!(value(&options, "vo"), Some("libmpv"));
        assert_eq!(value(&options, "video-timing-offset"), Some("0"));
    }

    #[test]
    fn a_buffer_filled_in_bursts_rests_until_little_is_left() {
        let mut profile = StartupProfile::render_api();

        assert_eq!(value(&profile.options(), "cache-secs"), None);
        assert_eq!(value(&profile.options(), "demuxer-hysteresis-secs"), None);

        profile.cache = CacheProfile::IN_BURSTS;

        let options = profile.options();

        assert_eq!(value(&options, "cache-secs"), Some("150"));
        assert_eq!(value(&options, "demuxer-readahead-secs"), Some("150"));
        assert_eq!(value(&options, "demuxer-hysteresis-secs"), Some("60"));
        assert_eq!(
            value(&options, "stream-lavf-o"),
            Some("multiple_requests=1,request_size=1048576")
        );
        assert_eq!(value(&options, "curl-max-request-size"), Some("1048576"));
    }

    #[test]
    fn surface_view_profile_draws_nothing_before_it_has_a_surface() {
        let options = StartupProfile::surface_view().options();

        assert_eq!(value(&options, "vo"), Some("null"));
        assert_eq!(value(&options, "hwdec"), Some("mediacodec,mediacodec-copy"));
        assert_eq!(value(&options, "video-timing-offset"), None);
    }

    #[test]
    fn only_a_decoder_of_android_is_watched() {
        let android = StartupProfile::surface_view();

        assert!(android.may_wait_for_a_decoder());
        assert!(!StartupProfile::render_api().may_wait_for_a_decoder());
        assert!(!StartupProfile::avfoundation_layer().may_wait_for_a_decoder());

        let software = android.decoding_in_software();

        assert!(!software.may_wait_for_a_decoder());
        assert_eq!(value(&software.options(), "hwdec"), Some("no"));
    }

    #[test]
    fn surface_view_profile_is_cheap_but_keeps_dark_gradients_smooth() {
        let options = StartupProfile::surface_view().options();

        let cheap = options.iter().position(|(name, _)| name == "profile");
        let smooth = options.iter().position(|(name, _)| name == "dither");

        assert_eq!(value(&options, "profile"), Some("fast"));
        assert_eq!(value(&options, "dither"), Some("fruit"));
        assert!(cheap < smooth);
    }

    #[test]
    fn avfoundation_profile_leaves_the_frames_as_they_are() {
        let options = StartupProfile::avfoundation_layer().options();

        assert_eq!(value(&options, "vo"), Some("avfoundation"));
        assert_eq!(value(&options, "avfoundation-presentation"), Some("host"));
        assert_eq!(value(&options, "avfoundation-composite-osd"), Some("no"));
        assert_eq!(value(&options, "sub-use-margins"), Some("no"));
        assert_eq!(value(&options, "video-rotate"), Some("no"));
        assert_eq!(value(&options, "hwdec"), Some("auto-safe"));
        assert_eq!(value(&options, "video-timing-offset"), None);
    }

    #[test]
    fn only_a_film_on_a_desktop_keeps_the_output_awake() {
        let video = StartupProfile::render_api().options();

        assert_eq!(value(&video, KEEP_OUTPUT_AWAKE), Some("yes"));

        for profile in [
            StartupProfile::surface_view(),
            StartupProfile::avfoundation_layer(),
            StartupProfile::headless(),
            StartupProfile::audio_only(),
            StartupProfile::thumbnail(),
        ] {
            let options = profile.options();

            assert_eq!(value(&options, KEEP_OUTPUT_AWAKE), None, "{}", profile.name);
        }
    }

    #[test]
    fn thumbnail_profile_seeks_to_keyframes_without_audio() {
        let options = StartupProfile::thumbnail().options();

        assert_eq!(value(&options, "hr-seek"), Some("no"));
        assert_eq!(value(&options, "aid"), Some("no"));
        assert_eq!(value(&options, "pause"), Some("yes"));
    }

    #[test]
    fn extra_options_win_over_defaults() {
        let options = StartupProfile::headless()
            .with_option("keep-open", "always")
            .options();

        assert_eq!(value(&options, "keep-open"), Some("always"));
    }
}
