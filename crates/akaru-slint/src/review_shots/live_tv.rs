use akaru_app::{
    ServerId, ServerItemId,
    live_tv::{
        ChannelEntry, ChannelKey, DvrEntry, DvrSnapshot, Guide, GuideRange, RecordingChoice,
        RecordingMode, RecordingOption, RecordingOptionValue, RecordingRule, RecordingState,
        TvChannel, TvProgramme, TvRecording,
    },
};
use slint::{ComponentHandle, ModelRc};

use super::{Shots, still};
use crate::{LiveTvData, PageKind, VideoData, VideoMenuKind, pages::live_tv};

const GUIDE_START: i64 = 1_799_971_200;
const GUIDE_NOW: i64 = GUIDE_START + 20 * 3_600 + 1_260;

pub(super) fn live_channels() -> Vec<ChannelEntry> {
    let server = ServerId::new("living-room");

    [
        ("2.1", "KTVU"),
        ("4.1", "KRON"),
        ("5.1", "KPIX"),
        ("7.1", "KGO"),
        ("9.1", "KQED"),
        ("11.1", "KNTV"),
        ("14.1", "KDTV"),
        ("20.1", "KOFY"),
        ("26.1", "KTSF"),
        ("32.1", "KMTP"),
        ("36.1", "KICU"),
        ("44.1", "KBCW"),
        ("54.1", "KTEH"),
        ("60.1", "KCSM"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (number, name))| {
        let id = ServerItemId::new(format!("channel-{index}"));

        ChannelEntry {
            key: ChannelKey {
                server: server.clone(),
                channel: id.clone(),
            },
            channel: TvChannel {
                id,
                identifier: Some(number.to_owned()),
                name: name.to_owned(),
                number: Some(number.to_owned()),
                logo: None,
            },
            favourite: matches!(index, 4 | 6),
        }
    })
    .collect()
}

pub(super) fn live_programmes(
    guide_start: i64,
    channels: &[ChannelEntry],
) -> Vec<DvrEntry<TvProgramme>> {
    let shows = [
        ("Evening News", Some("Bay Area Tonight"), 3_600),
        ("The Harbour", Some("Coastline"), 1_800),
        ("Night Market", None, 5_400),
        ("Weather Watch", Some("Weather Watch"), 1_800),
        ("City Council Live", None, 7_200),
        ("Late Film: Fog Bound", None, 6_300),
        ("Kitchen Lab", Some("Kitchen Lab"), 2_700),
        ("Night Shift", Some("Night Shift"), 3_600),
    ];
    let mut programmes = Vec::new();

    for (row, entry) in channels.iter().enumerate() {
        let mut start = guide_start + 16 * 3_600 + (row as i64 % 3) * 900;
        let mut index = row;

        while start < guide_start + 26 * 3_600 {
            let (title, series, length) = shows[index % shows.len()];

            programmes.push(DvrEntry {
                server: entry.key.server.clone(),
                value: TvProgramme {
                    id: ServerItemId::new(format!("{row}-{start}")),
                    channel: entry.key.channel.clone(),
                    title: title.to_owned(),
                    series: series.map(str::to_owned),
                    summary: Some("Stories from around the bay, live from the newsroom.".into()),
                    airtime: GuideRange {
                        start,
                        end: start + length,
                    },
                    can_record_series: series.is_some(),
                },
            });
            start += length;
            index += 3;
        }
    }

    programmes
}

pub(super) fn review_live_tv(shots: &Shots) {
    let data = shots.ui.global::<LiveTvData>();
    let channels = live_channels();
    let programmes = live_programmes(GUIDE_START, &channels);

    let guide = Guide::new(
        GuideRange {
            start: GUIDE_START,
            end: GUIDE_START + 7 * 86_400,
        },
        channels,
        programmes,
        Vec::new(),
    );
    let logos = std::collections::BTreeMap::new();
    let offset = ((GUIDE_NOW - GUIDE_START - 1_800) as f32 / 1_800.0) * 240.0;

    shots.ui.set_page(PageKind::LiveTv);
    shots.ui.set_rail_current(crate::navigation::RAIL_LIVE_TV);
    data.set_tab(0);
    data.set_notice(crate::Notice::default());
    data.set_dialog(0);
    live_tv::setup_guide(&data, &guide);
    live_tv::paint_channels(&data, &guide, GUIDE_NOW, &logos);
    data.set_time_offset(-offset);
    data.set_channel_offset(0.0);
    live_tv::paint_window(
        &data,
        &guide,
        live_tv::viewport(
            data.get_guide_row(),
            offset,
            0.0,
            shots.size.width as f32 - 320.0,
            640.0,
        ),
        GUIDE_NOW,
        &logos,
    );
    shots.take("80-live-tv-guide.png");

    data.set_tab(1);
    shots.take("81-live-tv-channels.png");

    let server = ServerId::new("living-room");
    let recording = |id: &str, title: &str, series: Option<&str>, hours: i64, state| DvrEntry {
        server: server.clone(),
        value: TvRecording {
            id: ServerItemId::new(id),
            title: title.to_owned(),
            series: series.map(str::to_owned),
            start: Some(GUIDE_START + hours * 3_600),
            state,
            playable: (state == RecordingState::Recorded).then(|| ServerItemId::new(id)),
        },
    };
    let rule = |id: &str, title: &str, mode, options: Vec<RecordingOption>| DvrEntry {
        server: server.clone(),
        value: RecordingRule {
            id: ServerItemId::new(id),
            title: title.to_owned(),
            mode,
            options,
        },
    };
    let padding = RecordingOption {
        id: "PrePaddingSeconds".into(),
        label: "Start early (seconds)".into(),
        value: RecordingOptionValue::Number {
            value: 120,
            minimum: Some(0),
        },
    };
    let new_only = RecordingOption {
        id: "RecordNewOnly".into(),
        label: "New episodes only".into(),
        value: RecordingOptionValue::Toggle(true),
    };
    let quality = RecordingOption {
        id: "minVideoQuality".into(),
        label: "Quality".into(),
        value: RecordingOptionValue::Choice {
            value: "720".into(),
            choices: vec![
                RecordingChoice {
                    value: "0".into(),
                    label: "Any".into(),
                },
                RecordingChoice {
                    value: "720".into(),
                    label: "HD only".into(),
                },
            ],
        },
    };

    let snapshot = DvrSnapshot {
        recordings: vec![
            recording(
                "r1",
                "Evening News",
                Some("Bay Area Tonight"),
                44,
                RecordingState::Scheduled,
            ),
            recording(
                "r2",
                "Kitchen Lab",
                Some("Kitchen Lab"),
                20,
                RecordingState::Recording,
            ),
            recording(
                "r3",
                "City Council Live",
                None,
                70,
                RecordingState::Scheduled,
            ),
            recording(
                "r4",
                "Night Shift",
                Some("Night Shift"),
                -24,
                RecordingState::Recorded,
            ),
            recording(
                "r5",
                "Night Shift",
                Some("Night Shift"),
                -48,
                RecordingState::Recorded,
            ),
            recording(
                "r6",
                "Late Film: Fog Bound",
                None,
                -30,
                RecordingState::Failed,
            ),
        ],
        rules: vec![
            rule(
                "s1",
                "Bay Area Tonight",
                RecordingMode::Series,
                vec![new_only.clone(), padding.clone()],
            ),
            rule(
                "s2",
                "Kitchen Lab",
                RecordingMode::Series,
                vec![new_only.clone()],
            ),
            rule("s3", "City Council Live", RecordingMode::Airing, Vec::new()),
        ],
        failures: Vec::new(),
    };

    live_tv::paint_dvr(&data, &snapshot);
    data.set_tab(2);
    shots.take("82-live-tv-recordings.png");

    data.set_tab(3);
    shots.take("83-live-tv-rules.png");

    data.set_tab(0);
    data.set_dialog_title("Evening News".into());
    data.set_dialog_detail(
        "20:00 to 21:00\n\nStories from around the bay, live from the newsroom.".into(),
    );
    data.set_dialog_airing("Record programme".into());
    data.set_dialog_series("Record series".into());
    data.set_editing_series(true);
    data.set_dialog_watch(true);
    data.set_confirm_action("Record".into());
    data.set_options(live_tv::option_rows(&[new_only, padding, quality]));
    data.set_dialog(1);
    shots.take("84-live-tv-record.png");

    data.set_dialog(0);
    data.set_lineup(ModelRc::default());
    data.set_shelf(ModelRc::default());
    data.set_banner_title("".into());
    data.set_banner_detail("".into());
    data.set_banner_channel(-1);
    data.set_notice(crate::Notice {
        kind: crate::NoticeKind::Setup,
        title: "No channels yet".into(),
        ..Default::default()
    });
    shots.take("85-live-tv-empty.png");

    let video = shots.ui.global::<VideoData>();

    shots.ui.set_page(PageKind::Player);
    video.set_menu(VideoMenuKind::None);
    video.set_diagnostics("".into());
    video.set_series_title("9.1 · KQED".into());
    video.set_episode_title("Evening News".into());
    video.set_live(true);
    video.set_can_seek(false);
    video.set_can_advance(true);
    video.set_time_text("Live".into());
    video.set_still(still(200));
    shots.take("86-live-player.png");

    video.set_can_seek(true);
    video.set_progress(0.82);
    video.set_buffered(1.0);
    video.set_time_text("Live · 04:12 behind".into());
    shots.take("87-live-player-timeshift.png");

    video.set_live(false);
    video.set_can_seek(true);
}
