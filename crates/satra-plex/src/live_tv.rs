use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use satra_servers::{
    ClientIdentity, Dvr, GuideRange, LiveStream, LiveTv, MediaRequest, RecordingChoice,
    RecordingEdits, RecordingMode, RecordingOption, RecordingOptionValue, RecordingRule,
    RecordingState, RecordingTemplate, RequestMode, ServerConnection, ServerError, ServerResult,
    TimeshiftWindow, TunerLease, TvChannel, TvProgramme, TvRecording, apply_recording_edits,
    detached_tune, number, scalar, segment,
};
use satra_types::ServerItemId;
use serde_json::Value;
use tokio::{sync::watch, time::sleep};
use url::form_urlencoded;

use crate::{PlexClient, container};

fn entries(value: &Value) -> &[Value] {
    match value {
        Value::Array(values) => values,
        Value::Object(_) => std::slice::from_ref(value),
        _ => &[],
    }
}

fn first(value: &Value) -> &Value {
    entries(value).first().unwrap_or(&Value::Null)
}

fn flag(value: &Value) -> bool {
    value
        .as_bool()
        .or_else(|| scalar(value).map(|value| matches!(value.as_str(), "1" | "true")))
        .unwrap_or_default()
}

fn integer(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn channel_id(dvr: &str, identifier: &str) -> ServerItemId {
    ServerItemId::new(format!("{dvr}/{identifier}"))
}

fn channel_identifier(channel: &Value) -> Option<String> {
    scalar(&channel["identifier"])
        .or_else(|| scalar(&channel["channelIdentifier"]))
        .or_else(|| scalar(&channel["id"]))
        .or_else(|| scalar(&channel["key"]))
        .or_else(|| scalar(&channel["ratingKey"]))
}

struct Provider {
    id: String,
    grid: String,
}

struct Lineup {
    dvr: String,
    providers: Vec<Provider>,
    enabled: Option<HashSet<String>>,
}

impl PlexClient {
    async fn tv_lineups(&self) -> ServerResult<Vec<Lineup>> {
        let response = self
            .connection
            .json(MediaRequest::get("/livetv/dvrs"), "Plex DVRs")
            .await?;
        let dvrs = entries(&container(&response)["Dvr"]);

        if dvrs.is_empty() {
            return Ok(Vec::new());
        }

        let response = self
            .connection
            .json(MediaRequest::get("/media/providers"), "Plex providers")
            .await?;
        let providers = entries(&container(&response)["MediaProvider"]);
        let mut lineups = Vec::new();

        for dvr in dvrs {
            let Some(key) = scalar(&dvr["key"]) else {
                continue;
            };
            let key = key.trim_start_matches("/livetv/dvrs/");
            let lineup = scalar(&dvr["lineup"]).unwrap_or_default();
            let mappings = entries(&dvr["ChannelMapping"]);
            let enabled = (!mappings.is_empty()).then(|| {
                mappings
                    .iter()
                    .filter(|row| row["enabled"].is_null() || flag(&row["enabled"]))
                    .filter_map(|row| scalar(&row["channelKey"]))
                    .collect()
            });
            let mut matching: Vec<_> = providers
                .iter()
                .filter_map(|row| {
                    let id = scalar(&row["identifier"])?;
                    let grid = entries(&row["Feature"])
                        .iter()
                        .find(|feature| feature["type"] == "grid")
                        .and_then(|feature| scalar(&feature["key"]))?;

                    let matches = !lineup.is_empty() && (lineup == id || grid.contains(&lineup));

                    Some((matches, Provider { id, grid }))
                })
                .collect();

            let any_matching = matching.iter().any(|(matches, _)| *matches);

            if any_matching {
                matching.retain(|(matches, _)| *matches);
            }

            lineups.push(Lineup {
                dvr: key.to_owned(),
                providers: matching.into_iter().map(|(_, provider)| provider).collect(),
                enabled,
            });
        }

        Ok(lineups)
    }

    async fn lineup_channels(&self, provider: &Provider) -> ServerResult<Value> {
        if provider.id.starts_with("tv.plex.providers.epg")
            && let Ok(response) = self
                .connection
                .json(MediaRequest::get("/lineups/plex/channels"), "Plex channels")
                .await
            && !channel_rows(&response).is_empty()
        {
            return Ok(response);
        }

        let id = segment(&provider.id);

        self.connection
            .json(
                MediaRequest::get(format!("/{id}/lineups/dvr/channels")),
                "Plex channels",
            )
            .await
    }
}

fn channel_rows(response: &Value) -> &[Value] {
    let channels = entries(&container(response)["Channel"]);

    if channels.is_empty() {
        entries(&container(response)["Metadata"])
    } else {
        channels
    }
}

#[async_trait]
impl LiveTv for PlexClient {
    async fn channels(&self) -> ServerResult<Vec<TvChannel>> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();

        for lineup in self.tv_lineups().await? {
            for provider in lineup.providers {
                let response = self.lineup_channels(&provider).await?;

                for row in channel_rows(&response) {
                    let Some(identifier) = channel_identifier(row) else {
                        continue;
                    };
                    let key = scalar(&row["key"]);
                    let id = channel_id(&lineup.dvr, &identifier);
                    let enabled = lineup.enabled.as_ref().is_none_or(|enabled| {
                        enabled.contains(&identifier)
                            || key.as_ref().is_some_and(|key| enabled.contains(key))
                    });

                    if enabled && seen.insert(id.clone()) {
                        result.push(TvChannel {
                            id,
                            name: scalar(&row["callSign"])
                                .or_else(|| scalar(&row["title"]))
                                .unwrap_or_else(|| identifier.clone()),
                            identifier: Some(identifier),
                            number: ["number", "channelNumber", "channelVcn", "vcn"]
                                .iter()
                                .find_map(|key| scalar(&row[*key])),
                            logo: scalar(&row["thumb"]),
                        });
                    }
                }
            }
        }

        Ok(result)
    }

    async fn guide(
        &self,
        channels: &[TvChannel],
        range: GuideRange,
    ) -> ServerResult<Vec<TvProgramme>> {
        let channels: HashSet<_> = channels.iter().map(|channel| &channel.id).collect();
        let mut result = Vec::new();
        let mut seen = HashSet::new();

        for lineup in self.tv_lineups().await? {
            for provider in lineup.providers {
                let mut start = range.start;

                while start < range.end {
                    let end = range.end.min(start.saturating_add(86_400));
                    let request = MediaRequest::get(&provider.grid)
                        .param("endsAt>", start)
                        .param("beginsAt<", end);
                    let response = self.connection.json(request, "Plex guide").await?;
                    let body = container(&response);
                    let hubs = entries(&body["Hub"])
                        .iter()
                        .flat_map(|hub| entries(&hub["Metadata"]));

                    for row in entries(&body["Metadata"]).iter().chain(hubs) {
                        let media = entries(&row["Media"]);
                        let airings = if media.is_empty() {
                            std::slice::from_ref(row)
                        } else {
                            media
                        };

                        for airing in airings {
                            if let Some(programme) = programme(row, airing, &lineup.dvr)
                                && range.overlaps(programme.airtime)
                                && channels.contains(&programme.channel)
                                && seen.insert((
                                    programme.id.clone(),
                                    programme.channel.clone(),
                                    programme.airtime.start,
                                ))
                            {
                                result.push(programme);
                            }
                        }
                    }

                    start = end;
                }
            }
        }

        Ok(result)
    }

    async fn tune(&self, channel: &ServerItemId) -> ServerResult<LiveStream> {
        let (dvr, identifier) =
            channel
                .as_str()
                .split_once('/')
                .ok_or(ServerError::InvalidInput {
                    field: "Plex channel",
                })?;
        let connection = self.connection.clone();
        let identifier = identifier.to_owned();

        let path = format!(
            "/livetv/dvrs/{}/channels/{}/tune",
            dotted_segment(dvr),
            dotted_segment(&identifier)
        );

        detached_tune(tune(connection, identifier, path)).await
    }
}

fn dotted_segment(value: &str) -> String {
    if value.bytes().all(|byte| byte == b'.') {
        segment(value)
    } else {
        segment(value).replace("%2E", ".")
    }
}

fn programme(row: &Value, airing: &Value, dvr: &str) -> Option<TvProgramme> {
    let identifier = scalar(&airing["channelIdentifier"])
        .or_else(|| scalar(&row["channelIdentifier"]))
        .or_else(|| scalar(&first(&airing["Channel"])["id"]))?;
    let start = integer(&airing["beginsAt"]).or_else(|| integer(&row["beginsAt"]))?;
    let end = integer(&airing["endsAt"]).or_else(|| integer(&row["endsAt"]))?;
    let series = scalar(&row["grandparentTitle"]);

    (end > start).then_some(TvProgramme {
        id: ServerItemId::new(scalar(&row["guid"]).or_else(|| scalar(&row["ratingKey"]))?),
        channel: channel_id(dvr, &identifier),
        title: scalar(&row["title"])?,
        can_record_series: series.is_some() || row["type"] == "episode",
        series,
        summary: scalar(&row["summary"]),
        airtime: GuideRange { start, end },
    })
}

fn capture(value: &Value) -> Option<TimeshiftWindow> {
    let read = |key| -> Option<f64> {
        let value: &Value = &value[key];
        let number = value.as_f64().or_else(|| value.as_str()?.parse().ok())?;

        number.is_finite().then_some(number)
    };
    let origin = read("timeStamp")?;
    let earliest = read("minOffsetAvailable")?;
    let latest = read("maxOffsetAvailable")?;

    (earliest >= 0.0 && latest >= earliest).then_some(TimeshiftWindow {
        origin,
        earliest,
        latest,
    })
}

struct TuneSession {
    path: String,
    rating: String,
    tuner_id: String,
    transcode_id: String,
}

impl TuneSession {
    fn timeline(&self, state: &str) -> MediaRequest {
        MediaRequest::get("/:/timeline")
            .mode(RequestMode::Report)
            .param("X-Plex-Session-Identifier", &self.tuner_id)
            .param("ratingKey", &self.rating)
            .param("key", &self.path)
            .param("state", state)
            .param("hasMDE", 1)
            .param("time", 0)
            .param("duration", 0)
            .param("playbackTime", 0)
    }
}

async fn tune(
    connection: Arc<ServerConnection>,
    identifier: String,
    path: String,
) -> ServerResult<LiveStream> {
    let mut session = TuneSession {
        path: path.clone(),
        rating: identifier,
        tuner_id: ClientIdentity::generate().installation_id(),
        transcode_id: ClientIdentity::generate().installation_id(),
    };

    let request =
        MediaRequest::write("POST", path).param("X-Plex-Session-Identifier", &session.tuner_id);
    let response = connection.json(request, "Plex tune").await;
    let body = response.as_ref().map_or(&Value::Null, container);
    let subscription = first(&body["MediaSubscription"]);
    let operation = first(&subscription["MediaGrabOperation"]);

    let metadata = if operation["Metadata"].is_null() {
        first(&body["Metadata"])
    } else {
        first(&operation["Metadata"])
    };
    let stream_path = scalar(&metadata["key"]);
    let status = integer(&body["status"]);
    let buffered = capture(first(&body["TranscodeSession"]))
        .or_else(|| capture(first(&metadata["TranscodeSession"])));

    if let Some(path) = &stream_path {
        session.path.clone_from(path);
    }
    if let Some(rating) = scalar(&metadata["ratingKey"]) {
        session.rating = rating;
    }

    let session = Arc::new(session);
    let mut tuner = TunerLease::new({
        let connection = connection.clone();
        let session = session.clone();

        async move {
            let _ = connection.request(session.timeline("stopped")).await;
            let _ = connection
                .request(
                    MediaRequest::get("/video/:/transcode/universal/stop")
                        .mode(RequestMode::Report)
                        .param("session", &session.transcode_id),
                )
                .await;
        }
    });

    response?;

    if let Some(code) = status.filter(|code| !matches!(code, 0 | 200)) {
        return Err(ServerError::PlaybackTerminated {
            code: code.try_into().unwrap_or(i32::MAX),
        });
    }

    let path = stream_path.ok_or(ServerError::NoPlayableStream)?;
    let (capture_tx, window) = watch::channel(buffered);
    let mut request = MediaRequest::get("/video/:/transcode/universal/decision")
        .mode(RequestMode::Report)
        .param("path", path)
        .param("mediaIndex", 0)
        .param("partIndex", 0)
        .param("protocol", "hls")
        .param("directPlay", 0)
        .param("directStream", 1)
        .param("directStreamAudio", 1)
        .param("subtitles", "none")
        .param("location", "lan")
        .param("fastSeek", 1)
        .param("X-Plex-Incomplete-Segments", 1)
        .param("X-Plex-Session-Identifier", &session.tuner_id)
        .param("session", &session.transcode_id);

    let decision = connection
        .json(request.clone(), "Plex live stream decision")
        .await?;

    if let Some(code) =
        integer(&container(&decision)["generalDecisionCode"]).filter(|code| *code >= 2000)
    {
        return Err(ServerError::PlaybackTerminated {
            code: code.try_into().unwrap_or(i32::MAX),
        });
    }

    request.path = "/video/:/transcode/universal/start.m3u8".into();

    let url = request.url(&connection.endpoint())?;

    tuner.heartbeat(async move {
        loop {
            sleep(Duration::from_secs(8)).await;

            if let Ok(response) = connection
                .json(session.timeline("playing"), "Plex live timeline")
                .await
            {
                let body = container(&response);
                let wrapper = first(&body["CaptureBuffer"]);

                let capture = capture(first(&wrapper["TranscodeSession"]))
                    .or_else(|| capture(first(&body["TranscodeSession"])));

                if let Some(capture) = capture {
                    capture_tx.send_replace(Some(capture));
                }
            }
        }
    });

    Ok(LiveStream {
        url,
        hls: true,
        window: Some(window),
        tuner,
    })
}

fn subscription_id(value: &str) -> &str {
    value.trim_start_matches("/media/subscriptions/")
}

fn recording_mode(row: &Value) -> RecordingMode {
    if integer(&row["type"]) == Some(2) {
        RecordingMode::Series
    } else {
        RecordingMode::Airing
    }
}

fn options(row: &Value) -> Vec<RecordingOption> {
    entries(&row["Setting"])
        .iter()
        .filter_map(|setting| {
            if flag(&setting["hidden"]) {
                return None;
            }

            let id = scalar(&setting["id"])?;
            let label = scalar(&setting["label"]).unwrap_or_else(|| id.clone());
            let current = if setting["value"].is_null() {
                &setting["default"]
            } else {
                &setting["value"]
            };
            let choices: Vec<_> = scalar(&setting["enumValues"])
                .into_iter()
                .flat_map(|list| {
                    list.split('|')
                        .map(|entry| {
                            let (value, label) = entry.split_once(':').unwrap_or((entry, entry));

                            RecordingChoice {
                                value: decode_component(value),
                                label: decode_component(label),
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .collect();

            let value = match setting["type"].as_str() {
                Some("bool") => RecordingOptionValue::Toggle(flag(current)),
                _ if !choices.is_empty() => RecordingOptionValue::Choice {
                    value: scalar(current).unwrap_or_default(),
                    choices,
                },
                Some("int") => RecordingOptionValue::Number {
                    value: integer(current).unwrap_or_default(),
                    minimum: integer(&setting["minimum"]),
                },
                Some("string" | "text") | None => {
                    RecordingOptionValue::Text(scalar(current).unwrap_or_default())
                }
                _ => return None,
            };

            Some(RecordingOption { id, label, value })
        })
        .collect()
}

fn decode_component(value: &str) -> String {
    form_urlencoded::parse(
        value
            .replace('+', "%2B")
            .replace('&', "%26")
            .replace('=', "%3D")
            .as_bytes(),
    )
    .next()
    .map_or_else(String::new, |(value, _)| value.into_owned())
}

fn prefs(mut request: MediaRequest, options: &[RecordingOption]) -> MediaRequest {
    for option in options {
        let value = match option.value {
            RecordingOptionValue::Toggle(value) => u8::from(value).to_string(),
            _ => option.wire_value(),
        };

        request = request.param(format!("prefs[{}]", option.id), value);
    }

    request
}

fn grab(row: &Value) -> Option<TvRecording> {
    let state = match row["status"].as_str() {
        Some("complete" | "completed") => RecordingState::Recorded,
        Some("grabbing" | "recording") => RecordingState::Recording,
        Some("error" | "failed") => RecordingState::Failed,
        Some("cancelled" | "canceled") => return None,
        _ => RecordingState::Scheduled,
    };
    let metadata = if row["Metadata"].is_null() {
        first(&row["Video"])
    } else {
        first(&row["Metadata"])
    };

    let playable = scalar(&row["linkedKey"])
        .or_else(|| scalar(&metadata["key"]))
        .and_then(|key| key.strip_prefix("/library/metadata/").map(str::to_owned))
        .filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()) && !id.is_empty())
        .filter(|_| state == RecordingState::Recorded)
        .map(ServerItemId::new);
    let id = if state == RecordingState::Recorded {
        playable.clone()?.as_str().to_owned()
    } else {
        scalar(&row["key"]).or_else(|| scalar(&row["id"]))?
    };

    Some(TvRecording {
        id: ServerItemId::new(id),
        title: scalar(&metadata["title"]).or_else(|| scalar(&row["title"]))?,
        series: scalar(&metadata["grandparentTitle"]),
        start: integer(&first(&metadata["Media"])["beginsAt"])
            .or_else(|| integer(&metadata["beginsAt"])),
        state,
        playable,
    })
}

impl PlexClient {
    async fn subscriptions(&self) -> ServerResult<Value> {
        let request = MediaRequest::get("/media/subscriptions")
            .mode(RequestMode::LiveRead)
            .param("includeGrabs", 1)
            .param("includeStorage", 1);

        self.connection.json(request, "Plex subscriptions").await
    }

    async fn templates(&self, programme: &TvProgramme) -> ServerResult<Vec<Value>> {
        let request = MediaRequest::get("/media/subscriptions/template")
            .mode(RequestMode::LiveRead)
            .param("guid", &programme.id);
        let response = self
            .connection
            .json(request, "Plex subscription template")
            .await?;

        Ok(entries(&container(&response)["SubscriptionTemplate"])
            .iter()
            .flat_map(|template| entries(&template["MediaSubscription"]))
            .cloned()
            .collect())
    }

    async fn write_dvr(&self, request: MediaRequest) -> ServerResult<()> {
        self.connection.request(request).await?;

        Ok(())
    }
}

#[async_trait]
impl Dvr for PlexClient {
    async fn recordings(&self) -> ServerResult<Vec<TvRecording>> {
        let scheduled = self.connection.json(
            MediaRequest::get("/media/subscriptions/scheduled").mode(RequestMode::LiveRead),
            "Plex recordings",
        );
        let scheduled = scheduled.await?;
        let subscriptions = self.subscriptions().await?;
        let existing = entries(&container(&subscriptions)["MediaSubscription"])
            .iter()
            .flat_map(|rule| entries(&rule["MediaGrabOperation"]));
        let mut seen = BTreeSet::new();

        Ok(entries(&container(&scheduled)["MediaGrabOperation"])
            .iter()
            .chain(existing)
            .filter_map(grab)
            .filter(|recording| seen.insert(recording.id.clone()))
            .collect())
    }

    async fn rules(&self) -> ServerResult<Vec<RecordingRule>> {
        let response = self.subscriptions().await?;

        Ok(entries(&container(&response)["MediaSubscription"])
            .iter()
            .filter_map(|row| {
                let key = scalar(&row["key"]).or_else(|| scalar(&row["id"]))?;

                Some(RecordingRule {
                    id: ServerItemId::new(subscription_id(&key)),
                    title: scalar(&row["title"])?,
                    mode: recording_mode(row),
                    options: options(row),
                })
            })
            .collect())
    }

    async fn recording_options(
        &self,
        programme: &TvProgramme,
    ) -> ServerResult<Vec<RecordingTemplate>> {
        Ok(self
            .templates(programme)
            .await?
            .iter()
            .filter(|row| {
                recording_mode(row) == RecordingMode::Airing || programme.can_record_series
            })
            .map(|row| RecordingTemplate {
                mode: recording_mode(row),
                options: options(row),
            })
            .collect())
    }

    async fn record(
        &self,
        programme: &TvProgramme,
        mode: RecordingMode,
        edits: &RecordingEdits,
    ) -> ServerResult<()> {
        let templates = self.templates(programme).await?;
        let row = templates
            .iter()
            .find(|row| recording_mode(row) == mode)
            .ok_or(ServerError::Unsupported {
                feature: "this recording mode",
            })?;
        let mut options = options(row);
        let mut request = MediaRequest::write("POST", "/media/subscriptions").param(
            "type",
            if mode == RecordingMode::Series {
                2
            } else {
                integer(&row["type"]).unwrap_or(4)
            },
        );

        apply_recording_edits(&mut options, edits)?;

        if let Some(parameters) = scalar(&row["parameters"]) {
            request.query.extend(
                form_urlencoded::parse(parameters.trim_start_matches('?').as_bytes())
                    .filter(|(key, _)| !key.to_ascii_lowercase().contains("token"))
                    .map(|(key, value)| (key.into_owned(), value.into_owned())),
            );
        }

        for key in ["targetLibrarySectionID", "targetSectionLocationID"] {
            if let Some(id) = number(&row[key]) {
                request = request.param(key, id);
            }
        }

        self.write_dvr(prefs(request, &options)).await
    }

    async fn update_rule(&self, id: &ServerItemId, edits: &RecordingEdits) -> ServerResult<()> {
        let mut rule = self
            .rules()
            .await?
            .into_iter()
            .find(|rule| rule.id == *id)
            .ok_or(ServerError::Status { code: 404 })?;
        let id = segment(id.as_str());

        apply_recording_edits(&mut rule.options, edits)?;

        self.write_dvr(prefs(
            MediaRequest::write("PUT", format!("/media/subscriptions/{id}")),
            &rule.options,
        ))
        .await
    }

    async fn remove_rule(&self, id: &ServerItemId) -> ServerResult<()> {
        let id = segment(id.as_str());

        self.write_dvr(MediaRequest::write(
            "DELETE",
            format!("/media/subscriptions/{id}"),
        ))
        .await
    }

    async fn cancel_recording(&self, id: &ServerItemId) -> ServerResult<()> {
        let id = id
            .as_str()
            .trim_start_matches('/')
            .trim_start_matches("media/grabbers/operations/");
        let id = segment(id);

        self.write_dvr(MediaRequest::write(
            "DELETE",
            format!("/media/grabbers/operations/{id}"),
        ))
        .await
    }

    async fn delete_recording(&self, id: &ServerItemId) -> ServerResult<()> {
        let id = segment(id.as_str());

        self.write_dvr(MediaRequest::write(
            "DELETE",
            format!("/library/metadata/{id}"),
        ))
        .await
    }
}
