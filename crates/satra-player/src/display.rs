use std::time::Duration;

use crate::mpv::PropertyValue;

pub const HDR_EXIT_SETTLE: Duration = Duration::from_millis(400);
const RATE_TOLERANCE: f64 = 0.0005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrMode {
    Auto,
    Off,
    On,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DolbyVisionMode {
    Auto,
    ConvertToHdr10,
    ToneMapToSdr,
    Passthrough,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DynamicRange {
    Sdr,
    Hdr10,
    Hdr10Plus,
    Hlg,
    DolbyVision { profile: u8 },
}

impl DynamicRange {
    pub fn is_hdr(self) -> bool {
        !matches!(self, Self::Sdr)
    }

    pub fn from_mpv(gamma: Option<&str>, dolby_vision_profile: Option<u8>) -> Self {
        if let Some(profile) = dolby_vision_profile {
            return Self::DolbyVision { profile };
        }
        match gamma {
            Some("pq") => Self::Hdr10,
            Some("hlg") => Self::Hlg,
            _ => Self::Sdr,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayCapabilities {
    pub current: DisplayMode,
    pub modes: Vec<DisplayMode>,
    pub hdr_supported: bool,
    pub dolby_vision_supported: bool,
    pub peak_nits: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentInfo {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f64>,
    pub dynamic_range: DynamicRange,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayMatchSettings {
    pub match_refresh_rate: bool,
    pub match_resolution: bool,
    pub hdr: HdrMode,
    pub dolby_vision: DolbyVisionMode,
    pub display_resample: bool,
    pub interpolation: bool,
}

impl Default for DisplayMatchSettings {
    fn default() -> Self {
        Self {
            match_refresh_rate: false,
            match_resolution: false,
            hdr: HdrMode::Auto,
            dolby_vision: DolbyVisionMode::Auto,
            display_resample: true,
            interpolation: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameTiming {
    AudioClock,
    DisplayResample { interpolation: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneMapping {
    None,
    Auto,
    Bt2390,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayDecision {
    pub switch_to: Option<DisplayMode>,
    pub hdr_output: bool,
    pub tone_mapping: ToneMapping,
    pub timing: FrameTiming,
}

impl DisplayDecision {
    pub fn properties(&self) -> Vec<(&'static str, PropertyValue)> {
        let mut properties = vec![(
            "target-colorspace-hint",
            PropertyValue::String(if self.hdr_output { "auto" } else { "no" }.into()),
        )];
        let tone_mapping = match self.tone_mapping {
            ToneMapping::None => "clip",
            ToneMapping::Auto => "auto",
            ToneMapping::Bt2390 => "bt.2390",
        };

        properties.push(("tone-mapping", PropertyValue::String(tone_mapping.into())));
        match self.timing {
            FrameTiming::AudioClock => {
                properties.push(("video-sync", PropertyValue::String("audio".into())));
                properties.push(("interpolation", PropertyValue::Flag(false)));
            }
            FrameTiming::DisplayResample { interpolation } => {
                properties.push((
                    "video-sync",
                    PropertyValue::String("display-resample".into()),
                ));
                properties.push(("interpolation", PropertyValue::Flag(interpolation)));
            }
        }
        properties
    }
}

pub fn nominal_refresh(rate: f64) -> f64 {
    for nominal in [
        24.0, 25.0, 30.0, 48.0, 50.0, 60.0, 72.0, 90.0, 100.0, 120.0, 144.0, 240.0,
    ] {
        let ntsc = nominal * 1000.0 / 1001.0;

        if (rate - nominal).abs() <= 0.02 {
            return nominal;
        }
        if (rate - ntsc).abs() <= 0.02 {
            return ntsc;
        }
    }
    rate
}

fn rates_match(display: f64, content: f64) -> Option<u32> {
    let ratio = nominal_refresh(display) / nominal_refresh(content);
    let multiple = ratio.round();
    (multiple >= 1.0 && (ratio - multiple).abs() / multiple <= RATE_TOLERANCE)
        .then_some(multiple as u32)
}

fn pick_mode(
    content: &ContentInfo,
    display: &DisplayCapabilities,
    settings: &DisplayMatchSettings,
) -> Option<DisplayMode> {
    let wanted_size = if settings.match_resolution {
        display
            .modes
            .iter()
            .filter(|mode| mode.width >= content.width && mode.height >= content.height)
            .min_by_key(|mode| mode.width * mode.height)
            .map(|mode| (mode.width, mode.height))
            .unwrap_or((display.current.width, display.current.height))
    } else {
        (display.current.width, display.current.height)
    };

    let refresh = match (settings.match_refresh_rate, content.frame_rate) {
        (true, Some(fps)) => display
            .modes
            .iter()
            .filter(|mode| (mode.width, mode.height) == wanted_size)
            .filter_map(|mode| {
                rates_match(mode.refresh_hz, fps).map(|multiple| (multiple, mode.refresh_hz))
            })
            .min_by_key(|(multiple, _)| *multiple)
            .map(|(_, refresh)| refresh)
            .unwrap_or(display.current.refresh_hz),
        _ => display.current.refresh_hz,
    };

    let target = DisplayMode {
        width: wanted_size.0,
        height: wanted_size.1,
        refresh_hz: refresh,
    };
    let unchanged = target.width == display.current.width
        && target.height == display.current.height
        && (target.refresh_hz - display.current.refresh_hz).abs() < 0.001;
    (!unchanged).then_some(target)
}

pub fn decide(
    content: &ContentInfo,
    display: &DisplayCapabilities,
    settings: &DisplayMatchSettings,
) -> DisplayDecision {
    let switch_to = pick_mode(content, display, settings);
    let refresh = switch_to.map_or(display.current.refresh_hz, |mode| mode.refresh_hz);
    let rate_locked = content
        .frame_rate
        .and_then(|fps| rates_match(refresh, fps))
        .is_some();

    let wants_hdr = match settings.hdr {
        HdrMode::Off => false,
        HdrMode::On => display.hdr_supported,
        HdrMode::Auto => display.hdr_supported && content.dynamic_range.is_hdr(),
    };
    let hdr_output = match (content.dynamic_range, settings.dolby_vision) {
        (DynamicRange::DolbyVision { .. }, DolbyVisionMode::ToneMapToSdr) => false,
        _ => wants_hdr,
    };
    let tone_mapping = if content.dynamic_range.is_hdr() && !hdr_output {
        ToneMapping::Bt2390
    } else if hdr_output {
        ToneMapping::None
    } else {
        ToneMapping::Auto
    };

    let timing = if rate_locked || !settings.display_resample {
        FrameTiming::AudioClock
    } else {
        FrameTiming::DisplayResample {
            interpolation: settings.interpolation,
        }
    };

    DisplayDecision {
        switch_to,
        hdr_output,
        tone_mapping,
        timing,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RestoreStep {
    LeaveHdr,
    Wait(Duration),
    RestoreMode(DisplayMode),
}

pub fn restore_plan(active: &DisplayDecision, original: DisplayMode) -> Vec<RestoreStep> {
    let mut steps = Vec::new();

    if active.hdr_output {
        steps.push(RestoreStep::LeaveHdr);
    }
    if active.switch_to.is_some() {
        if active.hdr_output {
            steps.push(RestoreStep::Wait(HDR_EXIT_SETTLE));
        }
        steps.push(RestoreStep::RestoreMode(original));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: u32, height: u32, refresh_hz: f64) -> DisplayMode {
        DisplayMode {
            width,
            height,
            refresh_hz,
        }
    }

    fn tv() -> DisplayCapabilities {
        DisplayCapabilities {
            current: mode(3840, 2160, 60.0),
            modes: vec![
                mode(3840, 2160, 60.0),
                mode(3840, 2160, 59.94),
                mode(3840, 2160, 50.0),
                mode(3840, 2160, 23.976),
                mode(3840, 2160, 24.0),
                mode(1920, 1080, 60.0),
                mode(1920, 1080, 23.976),
            ],
            hdr_supported: true,
            dolby_vision_supported: false,
            peak_nits: Some(800.0),
        }
    }

    fn film(dynamic_range: DynamicRange) -> ContentInfo {
        ContentInfo {
            width: 3840,
            height: 2160,
            frame_rate: Some(23.976_023),
            dynamic_range,
        }
    }

    fn matching() -> DisplayMatchSettings {
        DisplayMatchSettings {
            match_refresh_rate: true,
            ..DisplayMatchSettings::default()
        }
    }

    #[test]
    fn nominal_rounding_snaps_to_ntsc_and_integer_rates() {
        assert!((nominal_refresh(23.976) - 24000.0 / 1001.0).abs() < 1e-9);
        assert_eq!(nominal_refresh(59.999), 60.0);
        assert_eq!(nominal_refresh(47.3), 47.3);
    }

    #[test]
    fn matching_prefers_the_exact_rate_and_locks_to_audio() {
        let decision = decide(&film(DynamicRange::Sdr), &tv(), &matching());

        assert_eq!(decision.switch_to, Some(mode(3840, 2160, 23.976)));
        assert_eq!(decision.timing, FrameTiming::AudioClock);
        assert!(!decision.hdr_output);
    }

    #[test]
    fn falls_back_to_an_integer_multiple() {
        let mut display = tv();

        display
            .modes
            .retain(|mode| (mode.refresh_hz - 23.976).abs() > 0.01);

        let content = ContentInfo {
            frame_rate: Some(29.97),
            ..film(DynamicRange::Sdr)
        };

        let decision = decide(&content, &display, &matching());

        assert_eq!(decision.switch_to, Some(mode(3840, 2160, 59.94)));
    }

    #[test]
    fn without_matching_video_resamples_to_the_display() {
        let decision = decide(
            &film(DynamicRange::Sdr),
            &tv(),
            &DisplayMatchSettings::default(),
        );

        assert_eq!(decision.switch_to, None);
        assert_eq!(
            decision.timing,
            FrameTiming::DisplayResample {
                interpolation: false
            }
        );
    }

    #[test]
    fn hdr_auto_follows_content_and_display() {
        let mut sdr_display = tv();

        sdr_display.hdr_supported = false;

        let hdr = decide(
            &film(DynamicRange::Hdr10),
            &tv(),
            &DisplayMatchSettings::default(),
        );
        let tone_mapped = decide(
            &film(DynamicRange::Hdr10),
            &sdr_display,
            &DisplayMatchSettings::default(),
        );

        assert!(hdr.hdr_output);
        assert_eq!(hdr.tone_mapping, ToneMapping::None);
        assert!(!tone_mapped.hdr_output);
        assert_eq!(tone_mapped.tone_mapping, ToneMapping::Bt2390);
    }

    #[test]
    fn dolby_vision_can_be_forced_to_sdr() {
        let settings = DisplayMatchSettings {
            dolby_vision: DolbyVisionMode::ToneMapToSdr,
            ..DisplayMatchSettings::default()
        };

        let decision = decide(
            &film(DynamicRange::DolbyVision { profile: 8 }),
            &tv(),
            &settings,
        );

        assert!(!decision.hdr_output);
        assert_eq!(decision.tone_mapping, ToneMapping::Bt2390);
    }

    #[test]
    fn restoring_waits_after_hdr_exit_before_the_mode_change() {
        let decision = decide(&film(DynamicRange::Hdr10), &tv(), &matching());

        let plan = restore_plan(&decision, mode(3840, 2160, 60.0));

        assert_eq!(
            plan,
            [
                RestoreStep::LeaveHdr,
                RestoreStep::Wait(HDR_EXIT_SETTLE),
                RestoreStep::RestoreMode(mode(3840, 2160, 60.0))
            ]
        );
    }

    #[test]
    fn decision_maps_to_mpv_properties() {
        let decision = decide(
            &film(DynamicRange::Hdr10),
            &tv(),
            &DisplayMatchSettings::default(),
        );

        let properties = decision.properties();

        assert!(properties.contains(&(
            "target-colorspace-hint",
            PropertyValue::String("auto".into())
        )));
        assert!(properties.contains(&(
            "video-sync",
            PropertyValue::String("display-resample".into())
        )));
    }
}
