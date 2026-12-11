use std::{collections::HashSet, sync::Arc, time::Duration};

use akaru_servers::{
    Dvr, GuideRange, LiveStream, LiveTv, MediaRequest, PlaybackRequest, RecordingEdits,
    RecordingMode, RecordingOption, RecordingOptionValue, RecordingRule, RecordingState,
    RecordingTemplate, RequestMode, ServerConnection, ServerError, ServerResult, TunerLease,
    TvChannel, TvProgramme, TvRecording, apply_recording_edits, detached_tune, number, scalar,
    segment,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use url::Url;

use crate::{MediaBrowserClient, rows};

const PAGE_SIZE: usize = 1_000;

fn timestamp(value: &Value) -> Option<i64> {
    let value = value.as_str()?;

    OffsetDateTime::parse(value, &Rfc3339)
        .or_else(|_| OffsetDateTime::parse(&format!("{value}Z"), &Rfc3339))
        .ok()
        .map(OffsetDateTime::unix_timestamp)
}

fn date(timestamp: i64) -> ServerResult<String> {
    let date =
        OffsetDateTime::from_unix_timestamp(timestamp).map_err(|_| ServerError::InvalidInput {
            field: "guide date",
        })?;

    date.format(&Rfc3339)
        .map_err(|_| ServerError::InvalidInput {
            field: "guide date",
        })
}

impl MediaBrowserClient {
    async fn tv_pages(
        &self,
        query: MediaRequest,
        resource: &'static str,
    ) -> ServerResult<Vec<Value>> {
        let mut results = Vec::new();

        loop {
            let start = results.len();
            let request = query
                .clone()
                .param("startIndex", start)
                .param("limit", PAGE_SIZE);
            let mut page = self.connection.json(request, resource).await?;

            let total =
                number(&page["TotalRecordCount"]).and_then(|total| usize::try_from(total).ok());
            let items = page["Items"]
                .as_array_mut()
                .ok_or(ServerError::InvalidPayload { resource })?;
            let count = items.len();

            results.append(items);

            if count == 0 || total.map_or(count < PAGE_SIZE, |total| results.len() >= total) {
                return Ok(results);
            }
        }
    }

    async fn timer_defaults(&self, programme: &TvProgramme) -> ServerResult<Value> {
        let request = MediaRequest::get("/LiveTv/Timers/Defaults")
            .mode(RequestMode::Report)
            .param("programId", &programme.id);

        self.connection
            .json(request, "MediaBrowser timer defaults")
            .await
    }

    async fn write_dvr(&self, request: MediaRequest) -> ServerResult<()> {
        self.connection.request(request).await?;

        Ok(())
    }
}

#[async_trait]
impl LiveTv for MediaBrowserClient {
    async fn channels(&self) -> ServerResult<Vec<TvChannel>> {
        let query = MediaRequest::get("/LiveTv/Channels").param("userId", &self.user);
        let channels = self.tv_pages(query, "MediaBrowser channels").await?;

        Ok(channels
            .iter()
            .filter_map(|row| {
                let id = ServerItemId::new(scalar(&row["Id"])?);

                Some(TvChannel {
                    logo: row["ImageTags"]["Primary"]
                        .as_str()
                        .map(|_| format!("/Items/{}/Images/Primary", segment(id.as_str()))),
                    id,
                    identifier: None,
                    name: scalar(&row["Name"])?,
                    number: scalar(&row["ChannelNumber"]).or_else(|| scalar(&row["Number"])),
                })
            })
            .collect())
    }

    async fn guide(
        &self,
        channels: &[TvChannel],
        range: GuideRange,
    ) -> ServerResult<Vec<TvProgramme>> {
        if channels.is_empty() || range.start >= range.end {
            return Ok(Vec::new());
        }

        let channels: HashSet<_> = channels.iter().map(|channel| &channel.id).collect();
        let query = MediaRequest::get("/LiveTv/Programs")
            .param("userId", &self.user)
            .param("minEndDate", date(range.start)?)
            .param("maxStartDate", date(range.end)?)
            .param("sortBy", "StartDate")
            .param("sortOrder", "Ascending")
            .param("enableTotalRecordCount", true)
            .param("fields", "Overview");
        let programmes = self.tv_pages(query, "MediaBrowser guide").await?;

        Ok(programmes
            .iter()
            .filter_map(|row| {
                let channel = ServerItemId::new(scalar(&row["ChannelId"])?);
                let airtime = GuideRange {
                    start: timestamp(&row["StartDate"])?,
                    end: timestamp(&row["EndDate"])?,
                };
                let can_record_series = row["IsSeries"] == true;

                (channels.contains(&channel)
                    && airtime.start < airtime.end
                    && range.overlaps(airtime))
                .then_some(TvProgramme {
                    id: ServerItemId::new(scalar(&row["Id"])?),
                    channel,
                    title: scalar(&row["Name"])?,
                    series: scalar(&row["SeriesName"]),
                    summary: scalar(&row["Overview"]),
                    airtime,
                    can_record_series,
                })
            })
            .collect())
    }

    async fn tune(&self, channel: &ServerItemId) -> ServerResult<LiveStream> {
        let playback = PlaybackRequest::new(channel.clone());
        let mut request = self
            .playback_info_request(&playback)
            .mode(RequestMode::Report);

        if let Some((_, value)) = request
            .query
            .iter_mut()
            .find(|(key, _)| key == "AutoOpenLiveStream")
        {
            *value = "true".into();
        }
        if let Some(body) = &mut request.body {
            body["AutoOpenLiveStream"] = json!(true);
        }

        detached_tune(tune(
            self.connection.clone(),
            request,
            channel.clone(),
            self.client.installation_id(),
        ))
        .await
    }
}

fn live_stream_id(source: &Value) -> Option<String> {
    scalar(&source["LiveStreamId"]).or_else(|| {
        let mut url = Url::parse("http://localhost").ok()?;

        url = url.join(source["TranscodingUrl"].as_str()?).ok()?;

        url.query_pairs()
            .find(|(key, _)| key.eq_ignore_ascii_case("LiveStreamId"))
            .map(|(_, value)| value.into_owned())
    })
}

fn video_url(
    connection: &ServerConnection,
    source: &Value,
    id: &ServerItemId,
    device: String,
) -> ServerResult<(Url, &'static str)> {
    let direct = source["SupportsDirectPlay"] == true;
    let remux = source["SupportsDirectStream"] == true;

    if !direct
        && let Some(path) = source["TranscodingUrl"].as_str()
        && !path.is_empty()
    {
        return Ok((connection.resource_url(path)?, "Transcode"));
    }
    if !direct && !remux {
        return Err(ServerError::NoPlayableStream);
    }

    let container = scalar(&source["Container"]).ok_or(ServerError::NoPlayableStream)?;
    let container = segment(&container);
    let item = segment(id.as_str());
    let mut request = MediaRequest::get(format!("/Videos/{item}/stream.{container}"))
        .param("Static", true)
        .param("DeviceId", device);

    if let Some(media) = scalar(&source["Id"]) {
        request = request.param("MediaSourceId", media);
    }
    if let Some(live) = live_stream_id(source) {
        request = request.param("LiveStreamId", live);
    }

    Ok((
        request.url(&connection.endpoint())?,
        if direct { "DirectPlay" } else { "DirectStream" },
    ))
}

async fn tune(
    connection: Arc<ServerConnection>,
    request: MediaRequest,
    channel: ServerItemId,
    device: String,
) -> ServerResult<LiveStream> {
    let response = connection
        .json(request, "MediaBrowser live playback")
        .await?;
    let sources = rows(&response["MediaSources"]);
    let source = sources.first().ok_or(ServerError::NoPlayableStream)?;
    let live_ids: HashSet<_> = sources.iter().filter_map(live_stream_id).collect();
    let mut report = json!({
        "ItemId": channel.as_str(),
        "PositionTicks": 0,
        "CanSeek": false,
    });

    for (key, value) in [
        ("PlaySessionId", scalar(&response["PlaySessionId"])),
        ("MediaSourceId", scalar(&source["Id"])),
        ("LiveStreamId", live_stream_id(source)),
    ] {
        if let Some(value) = value {
            report[key] = json!(value);
        }
    }

    let mut tuner = TunerLease::new({
        let connection = connection.clone();
        let report = report.clone();

        async move {
            for id in live_ids {
                let request = MediaRequest::write("POST", "/LiveStreams/Close")
                    .mode(RequestMode::Report)
                    .param("liveStreamId", id);

                let _ = connection.request(request).await;
            }

            let _ = connection
                .request(session_report("/Sessions/Playing/Stopped", report))
                .await;
        }
    });
    let (url, method) = video_url(&connection, source, &channel, device)?;
    let hls = url.path().to_ascii_lowercase().ends_with(".m3u8");

    report["PlayMethod"] = json!(method);

    let _ = connection
        .request(session_report("/Sessions/Playing", report.clone()))
        .await;

    tuner.heartbeat(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(8)).await;

            let _ = connection
                .request(session_report("/Sessions/Playing/Progress", report.clone()))
                .await;
        }
    });

    Ok(LiveStream {
        url,
        hls,
        window: None,
        tuner,
    })
}

fn session_report(path: &str, body: Value) -> MediaRequest {
    MediaRequest::write("POST", path)
        .mode(RequestMode::Report)
        .body(body)
}

fn options(dto: &Value, mode: RecordingMode) -> Vec<RecordingOption> {
    let mut options = vec![
        numeric_option(dto, "PrePaddingSeconds", "Start early (seconds)"),
        numeric_option(dto, "PostPaddingSeconds", "End late (seconds)"),
    ];

    if mode == RecordingMode::Series {
        options.extend([
            toggle_option(dto, "RecordNewOnly", "New episodes only"),
            toggle_option(dto, "RecordAnyChannel", "Record on any channel"),
            toggle_option(dto, "RecordAnyTime", "Record at any time"),
            toggle_option(dto, "SkipEpisodesInLibrary", "Skip episodes in the library"),
            numeric_option(dto, "KeepUpTo", "Keep up to (0 for unlimited)"),
        ]);
    }

    options
}

fn numeric_option(dto: &Value, id: &str, label: &str) -> RecordingOption {
    RecordingOption {
        id: id.into(),
        label: label.into(),
        value: RecordingOptionValue::Number {
            value: dto[id].as_i64().unwrap_or_default(),
            minimum: Some(0),
        },
    }
}

fn toggle_option(dto: &Value, id: &str, label: &str) -> RecordingOption {
    RecordingOption {
        id: id.into(),
        label: label.into(),
        value: RecordingOptionValue::Toggle(dto[id] == true),
    }
}

fn apply_options(dto: &mut Value, mode: RecordingMode, edits: &RecordingEdits) -> ServerResult<()> {
    if !dto.is_object() {
        return Err(ServerError::InvalidPayload {
            resource: "MediaBrowser timer",
        });
    }

    let mut options = options(dto, mode);

    apply_recording_edits(&mut options, edits)?;

    for option in options {
        dto[option.id] = match option.value {
            RecordingOptionValue::Toggle(value) => json!(value),
            RecordingOptionValue::Number { value, .. } => json!(value),
            _ => continue,
        };
    }

    Ok(())
}

fn timer_path(mode: RecordingMode) -> &'static str {
    match mode {
        RecordingMode::Airing => "/LiveTv/Timers",
        RecordingMode::Series => "/LiveTv/SeriesTimers",
    }
}

fn recording(dto: &Value, state: RecordingState) -> Option<TvRecording> {
    let id = ServerItemId::new(scalar(&dto["Id"])?);

    Some(TvRecording {
        playable: (state == RecordingState::Recorded).then(|| id.clone()),
        id,
        title: scalar(&dto["Name"])?,
        series: scalar(&dto["SeriesName"]).or_else(|| scalar(&dto["ProgramInfo"]["SeriesName"])),
        start: timestamp(&dto["StartDate"]),
        state,
    })
}

#[async_trait]
impl Dvr for MediaBrowserClient {
    async fn recordings(&self) -> ServerResult<Vec<TvRecording>> {
        let scheduled =
            MediaRequest::get(timer_path(RecordingMode::Airing)).mode(RequestMode::LiveRead);
        let saved = MediaRequest::get("/LiveTv/Recordings")
            .mode(RequestMode::LiveRead)
            .param("userId", &self.user);

        let scheduled = self.tv_pages(scheduled, "MediaBrowser timers").await?;
        let saved = self.tv_pages(saved, "MediaBrowser recordings").await?;
        let mut result = Vec::new();

        for timer in scheduled {
            let state = match timer["Status"].as_str() {
                Some("Cancelled" | "Completed") => continue,
                Some("InProgress") => RecordingState::Recording,
                Some("Error" | "ConflictedNotOk") => RecordingState::Failed,
                _ => RecordingState::Scheduled,
            };

            result.extend(recording(&timer, state));
        }
        for item in saved.iter().filter(|item| item["Status"] != "InProgress") {
            result.extend(recording(item, RecordingState::Recorded));
        }

        Ok(result)
    }

    async fn rules(&self) -> ServerResult<Vec<RecordingRule>> {
        let mode = RecordingMode::Series;
        let query = MediaRequest::get(timer_path(mode)).mode(RequestMode::LiveRead);
        let rules = self.tv_pages(query, "MediaBrowser series timers").await?;

        Ok(rules
            .iter()
            .filter_map(|rule| {
                Some(RecordingRule {
                    id: ServerItemId::new(scalar(&rule["Id"])?),
                    title: scalar(&rule["Name"])?,
                    mode,
                    options: options(rule, mode),
                })
            })
            .collect())
    }

    async fn recording_options(
        &self,
        programme: &TvProgramme,
    ) -> ServerResult<Vec<RecordingTemplate>> {
        let defaults = self.timer_defaults(programme).await?;
        let mut templates = vec![RecordingTemplate {
            mode: RecordingMode::Airing,
            options: options(&defaults, RecordingMode::Airing),
        }];

        if programme.can_record_series {
            templates.push(RecordingTemplate {
                mode: RecordingMode::Series,
                options: options(&defaults, RecordingMode::Series),
            });
        }

        Ok(templates)
    }

    async fn record(
        &self,
        programme: &TvProgramme,
        mode: RecordingMode,
        edits: &RecordingEdits,
    ) -> ServerResult<()> {
        if mode == RecordingMode::Series && !programme.can_record_series {
            return Err(ServerError::Unsupported {
                feature: "series recording for this programme",
            });
        }

        let mut body = self.timer_defaults(programme).await?;

        apply_options(&mut body, mode, edits)?;

        self.write_dvr(MediaRequest::write("POST", timer_path(mode)).body(body))
            .await
    }

    async fn update_rule(&self, id: &ServerItemId, edits: &RecordingEdits) -> ServerResult<()> {
        let mode = RecordingMode::Series;
        let path = format!("{}/{}", timer_path(mode), segment(id.as_str()));
        let mut body = self
            .connection
            .json(
                MediaRequest::get(&path).mode(RequestMode::Report),
                "MediaBrowser series timer",
            )
            .await?;

        apply_options(&mut body, mode, edits)?;

        self.write_dvr(MediaRequest::write("POST", path).body(body))
            .await
    }

    async fn remove_rule(&self, id: &ServerItemId) -> ServerResult<()> {
        let path = format!(
            "{}/{}",
            timer_path(RecordingMode::Series),
            segment(id.as_str())
        );

        self.write_dvr(MediaRequest::write("DELETE", path)).await
    }

    async fn cancel_recording(&self, id: &ServerItemId) -> ServerResult<()> {
        let path = format!(
            "{}/{}",
            timer_path(RecordingMode::Airing),
            segment(id.as_str())
        );

        self.write_dvr(MediaRequest::write("DELETE", path)).await
    }

    async fn delete_recording(&self, id: &ServerItemId) -> ServerResult<()> {
        let path = format!("/LiveTv/Recordings/{}", segment(id.as_str()));

        self.write_dvr(MediaRequest::write("DELETE", path)).await
    }
}
