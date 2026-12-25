use akaru_app::{TtsDevice, TtsHost, TtsModelView, TtsRuntime, TtsSettings};
use akaru_tts::{
    DeviceError, Fit, HardwareProfile, InstallState, ModelId, RequirementCheck, RequirementKind,
    Voice,
};
use slint::{Color, ModelRc, VecModel};

use crate::{
    StatsPlot, StatsPlotKind, StatsPoint, TtsData, TtsModelRow, TtsTuning, TtsVoiceRow,
    form::{BUILT_FOR_TOUCH, MACHINE},
    text::size,
};

const GIB: u64 = 1 << 30;
const THIS_MACHINE: &str = if BUILT_FOR_TOUCH {
    "This device"
} else {
    "This computer"
};

fn memory(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

fn chart(
    kind: RequirementKind,
    checks: &[RequirementCheck],
    hardware: &HardwareProfile,
) -> StatsPlot {
    let title = match kind {
        RequirementKind::Memory => "Memory",
        RequirementKind::Threads => "Processor threads",
        RequirementKind::GpuMemory => "Graphics memory",
        RequirementKind::Disk => "Disk space",
    };
    let check = checks.iter().find(|c| c.kind == kind);
    let recommended = check.map_or(0, |check| check.recommended);
    let available = check.map_or_else(
        || {
            hardware
                .gpus
                .iter()
                .filter_map(|gpu| gpu.memory)
                .max()
                .unwrap_or_default()
        },
        |check| check.available,
    );

    let max = recommended.max(available).max(1) as f32;
    let format = |amount: u64| match kind {
        RequirementKind::Threads => amount.to_string(),
        RequirementKind::Disk => size(amount),
        RequirementKind::Memory | RequirementKind::GpuMemory => memory(amount),
    };
    let subtitle = match check {
        None => "Not needed".to_owned(),
        Some(_) if kind == RequirementKind::GpuMemory => "Optional, makes it faster".to_owned(),
        Some(c) => format!("At least {}", format(c.minimum)),
    };

    let point = |label: &str, value, shade| StatsPoint {
        label: label.into(),
        value: if check.is_none() && value == 0 {
            "—".into()
        } else {
            format(value).into()
        },
        fraction: value as f32 / max,
        shade,
        ..Default::default()
    };
    let points = vec![
        point(
            if kind == RequirementKind::Disk {
                "Needed"
            } else {
                "Recommended"
            },
            recommended,
            0.42,
        ),
        point(
            if kind == RequirementKind::Disk {
                "Free"
            } else {
                THIS_MACHINE
            },
            available,
            0.88,
        ),
    ];
    StatsPlot {
        title: title.into(),
        subtitle: subtitle.into(),
        kind: StatsPlotKind::Bars,
        points: ModelRc::new(VecModel::from(points)),
        ..Default::default()
    }
}

pub(super) const NO_ENGINE: &str = "This device can’t speak yet. Get “Speech Recognition & Synthesis” from Google Play, or download Kokoro.";
pub(super) const NO_ANSWER: &str =
    "The voices of this device didn’t answer. Try again, or download Kokoro.";
const NO_VOICE: &str = "There is no voice on this device yet. Add one in its settings under “text-to-speech”, or download Kokoro.";

const GREEN: Color = Color::from_rgb_u8(77, 210, 169);
const GREY: Color = Color::from_rgb_u8(160, 165, 175);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    Familiar,
    Every,
}

fn described(voice: &Voice, model: ModelId) -> String {
    let parts = match model {
        ModelId::Device => [&voice.language, &voice.gender, &voice.accent],
        _ => [&voice.language, &voice.accent, &voice.gender],
    };

    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ")
}

fn voice_rows(view: &TtsModelView, shown: Shown) -> (ModelRc<TtsVoiceRow>, i32) {
    let count = match shown {
        Shown::Familiar if view.familiar > 0 => view.familiar,
        _ => view.voices.len(),
    };
    let rows = view
        .voices
        .iter()
        .take(count)
        .map(|voice| TtsVoiceRow {
            name: voice.name.as_str().into(),
            detail: described(voice, view.spec.id).into(),
        })
        .collect::<Vec<_>>();
    let hidden = view.voices.len() - rows.len();

    (ModelRc::new(VecModel::from(rows)), hidden as i32)
}

fn device_row(view: &TtsModelView, shown: Shown) -> TtsModelRow {
    let (voices, hidden) = voice_rows(view, shown);
    let issue = match (&view.trouble, view.voices.is_empty()) {
        (Some(DeviceError::NoEngine), _) => NO_ENGINE,
        (Some(_), _) => NO_ANSWER,
        (None, true) => NO_VOICE,
        (None, false) => "",
    };
    let details = match view.voices.len() {
        0 => "No voices yet".to_owned(),
        1 => "1 voice".to_owned(),
        count => format!("{count} voices"),
    };

    TtsModelRow {
        name: view.spec.name.into(),
        summary: if issue.is_empty() {
            view.spec.summary.into()
        } else {
            "Easy on the battery, once this device can speak.".into()
        },
        details: details.into(),
        voices,
        hidden,
        more_voices: view.more_voices.into(),
        built_in: true,
        installed: view.state == InstallState::Installed,
        fit: "Needs a voice first".into(),
        tone: if issue.is_empty() { GREEN } else { GREY },
        issue: issue.into(),
        status: if issue.is_empty() {
            "Ready · Nothing to download".into()
        } else {
            issue.into()
        },
        ..Default::default()
    }
}

fn host_row(view: &TtsModelView, host: &TtsHost) -> TtsModelRow {
    let (voices, hidden) = voice_rows(view, Shown::Every);

    TtsModelRow {
        name: host.name.as_str().into(),
        summary: format!("Reads for this {MACHINE} while Akaru is open there.").into(),
        details: format!("{} · {} voices", view.spec.name, view.voices.len()).into(),
        voices,
        hidden,
        built_in: true,
        installed: true,
        fit: "A paired computer".into(),
        tone: GREEN,
        status: "Nothing to download".into(),
        ..Default::default()
    }
}

pub(super) fn warn_of_the_battery(row: &mut TtsModelRow, view: &TtsModelView) {
    row.summary = format!(
        "Akaru’s own voices. They are a download of {} and keep the processor busy, so the battery empties sooner.",
        size(view.spec.download_bytes())
    )
    .into();

    if view.fit != Fit::Unsupported {
        row.fit = "Uses more battery".into();
        row.tone = GREY;
    }
}

pub(super) fn threads_to_give(hardware: &HardwareProfile) -> u32 {
    if BUILT_FOR_TOUCH {
        (hardware.threads / 2).max(1)
    } else {
        hardware.threads
    }
}

pub(crate) fn model_row(
    view: &TtsModelView,
    hardware: &HardwareProfile,
    shown: Shown,
) -> TtsModelRow {
    if let Some(host) = &view.host {
        return host_row(view, host);
    }

    if view.is_of_device() {
        return device_row(view, shown);
    }

    let spec = view.spec;
    let bytes = spec.download_bytes();
    let (fit, tone) = match view.fit {
        Fit::Comfortable => (format!("Runs well on this {MACHINE}"), GREEN),
        Fit::Workable | Fit::Slow => (
            "Works, a little slower".to_owned(),
            Color::from_rgb_u8(235, 179, 84),
        ),
        Fit::Unsupported => (
            format!("Too heavy for this {MACHINE}"),
            Color::from_rgb_u8(249, 112, 121),
        ),
    };
    let mut issue = "";

    if bytes == 0 || spec.voices.is_empty() {
        issue = "This model doesn’t work in this version of Akaru.";
    } else if let Some(check) = view.checks.iter().find(|check| {
        check.fit() == Fit::Unsupported
            && !(check.kind == RequirementKind::Disk && view.state == InstallState::Installed)
    }) {
        issue = match check.kind {
            RequirementKind::Memory => "Not enough memory. Try a smaller model.",
            RequirementKind::Threads => "Too few processor threads. Try a smaller model.",
            RequirementKind::Disk => "Not enough free space. Free some up to download this model.",
            RequirementKind::GpuMemory => "Not enough graphics memory.",
        };
    }

    let (voices, hidden) = voice_rows(view, shown);
    let charts: Vec<_> = [
        RequirementKind::Memory,
        RequirementKind::Threads,
        RequirementKind::GpuMemory,
        RequirementKind::Disk,
    ]
    .into_iter()
    .map(|kind| chart(kind, &view.checks, hardware))
    .collect();
    let details = if bytes == 0 {
        spec.license.to_owned()
    } else {
        format!("{} · {}", size(bytes), spec.license)
    };

    let mut row = TtsModelRow {
        name: spec.name.into(),
        summary: spec.summary.into(),
        details: details.into(),
        voices,
        hidden,
        charts: ModelRc::new(VecModel::from(charts)),
        installed: view.state == InstallState::Installed,
        fit: fit.into(),
        tone,
        issue: issue.into(),
        ..Default::default()
    };

    match view.state {
        InstallState::Missing => {
            row.status = if issue.is_empty() {
                "Not downloaded".into()
            } else {
                issue.into()
            }
        }

        InstallState::Installed => row.status = format!("Installed · {}", size(bytes)).into(),
        InstallState::Partial { downloaded, total } => progress(&mut row, downloaded, total, false),
    }
    row
}

pub(crate) fn recommended(models: &[TtsModelView]) -> usize {
    let place = |id: ModelId| {
        models
            .iter()
            .position(|model| model.spec.id == id && model.host.is_none())
    };

    place(ModelId::Device)
        .filter(|&index| models[index].state == InstallState::Installed)
        .or_else(|| {
            place(ModelId::Qwen3Tts06b).filter(|&index| models[index].fit == Fit::Comfortable)
        })
        .or_else(|| place(ModelId::Kokoro82m))
        .unwrap_or(0)
}

pub(crate) fn runtime(runtime: &TtsRuntime) -> &'static str {
    if runtime.graphics_card.is_some() {
        "On the graphics card"
    } else {
        "On the processor"
    }
}

pub(crate) fn progress(row: &mut TtsModelRow, done: u64, total: u64, running: bool) {
    row.downloading = running;
    row.partial = !running;
    row.progress = (done as f32 / total.max(1) as f32).min(1.0);
    row.status = format!(
        "{} · {} of {} · {:.0}%",
        if running { "Downloading" } else { "Paused" },
        size(done),
        size(total),
        row.progress * 100.0
    )
    .into();
}

pub(crate) fn preferences(data: &TtsData<'_>, settings: &TtsSettings, on_a_phone: bool) {
    let advanced = &settings.advanced;
    let device = match advanced.device {
        TtsDevice::Automatic => "Automatic",
        TtsDevice::Processor => "Processor",
        TtsDevice::GraphicsCard => "Graphics card",
    };

    let by_computer = settings.host.is_some();
    let by_another = by_computer || settings.model == Some(ModelId::Device);
    let threads = advanced
        .threads
        .map_or_else(|| "Automatic".to_owned(), |count| count.to_string());

    let tuning = [
        (
            !on_a_phone && !by_computer,
            "Device",
            "device",
            device.to_owned(),
        ),
        (!by_another, "Processor threads", "threads", threads),
        (
            true,
            "Sentence pause",
            "sentence",
            format!("{} ms", advanced.sentence_pause_ms),
        ),
        (
            true,
            "Paragraph pause",
            "paragraph",
            format!("{} ms", advanced.paragraph_pause_ms),
        ),
        (
            !by_another,
            "Sentences prepared ahead",
            "ahead",
            advanced.lookahead_sentences.to_string(),
        ),
    ]
    .into_iter()
    .filter(|(has_an_effect, ..)| *has_an_effect)
    .map(|(_, label, key, value)| TtsTuning {
        label: label.into(),
        key: key.into(),
        value: value.into(),
    })
    .collect::<Vec<_>>();

    data.set_tuning(ModelRc::new(VecModel::from(tuning)));
    data.set_speed(format!("{:.1}×", settings.speed).into());
    data.set_follow(settings.follow_text);
    data.set_highlight(settings.highlight);
    data.set_custom(settings.highlight_color.is_some());

    if let Some(rgb) = settings.highlight_color {
        data.set_chosen(Color::from_argb_encoded(rgb | 0xff000000));
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::TtsModelView;
    use akaru_tts::{Gpu, HardwareProfile, InstallState, ModelId, catalog};

    use super::recommended;

    #[test]
    fn the_natural_voice_is_recommended_only_where_it_runs_well() {
        let mut hardware = HardwareProfile {
            memory_total: 32 << 30,
            threads: 16,
            disk_free: 64 << 30,
            gpus: vec![Gpu {
                name: "Graphics".into(),
                memory: Some(16 << 30),
            }],
            ..Default::default()
        };
        let choice = |hardware: &HardwareProfile| {
            let models = catalog()
                .iter()
                .map(|spec| TtsModelView::downloadable(spec, InstallState::Missing, hardware))
                .collect::<Vec<_>>();

            models[recommended(&models)].spec.id
        };

        assert_eq!(choice(&hardware), ModelId::Qwen3Tts06b);

        hardware.gpus.clear();

        assert_eq!(choice(&hardware), ModelId::Kokoro82m);
    }
}
