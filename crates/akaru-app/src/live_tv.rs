mod guide;
#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, sync::Arc, time::SystemTime};

pub use akaru_servers::{
    GuideRange, RecordingChoice, RecordingEdits, RecordingMode, RecordingOption,
    RecordingOptionValue, RecordingRule, RecordingState, RecordingTemplate, TimeshiftWindow,
    TvChannel, TvProgramme, TvRecording,
};
use akaru_servers::{LiveStream, ServerSession, TunerLease};
use akaru_store::{Record, TableSpec};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use url::Url;

pub use self::guide::{Guide, GuideCell, GuideViewport, GuideWindow, NowNext};
use crate::{
    App, LiveChannel, LiveLink, MediaError, ProfileError, ProfileId, ProfilePreferenceError,
    RequestHeader, ServerId, ServerItemId,
    context::{ProfilePreference, capability},
    media::MediaProfile,
};

#[derive(Default, Deserialize, Serialize)]
struct LiveTvSettings {
    enabled: bool,
}

impl Record for LiveTvSettings {}

impl ProfilePreference for LiveTvSettings {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("live_tv_settings");
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct ChannelKey {
    pub server: ServerId,
    pub channel: ServerItemId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelEntry {
    pub key: ChannelKey,
    pub channel: TvChannel,
    pub favourite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DvrEntry<T> {
    pub server: ServerId,
    pub value: T,
}

#[derive(Debug, thiserror::Error)]
pub enum LiveTvError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Preferences(#[from] ProfilePreferenceError),
    #[error("this channel isn’t on your server any more. Refresh Live TV")]
    ChannelNotFound,
    #[error("the profile changed. Open Live TV again")]
    ProfileChanged,
    #[error("you’re offline. Live TV needs a connection")]
    Offline,
}

#[derive(Debug)]
pub struct TvFailure {
    pub server: ServerId,
    pub error: MediaError,
}

#[derive(Default)]
pub struct DvrSnapshot {
    pub recordings: Vec<DvrEntry<TvRecording>>,
    pub rules: Vec<DvrEntry<RecordingRule>>,
    pub failures: Vec<TvFailure>,
}

#[derive(Default, Deserialize, Serialize)]
struct ChannelFavourites(BTreeSet<ChannelKey>);

impl Record for ChannelFavourites {}

impl ProfilePreference for ChannelFavourites {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("live_tv_favourites");
}

#[derive(Clone)]
pub struct LiveStreamAccess {
    session: Arc<ServerSession>,
    endpoint: Url,
}

impl LiveStreamAccess {
    pub fn headers(&self, url: &Url) -> Result<Vec<RequestHeader>, MediaError> {
        if self.session.endpoint().as_ref() != Some(&self.endpoint) {
            return Err(MediaError::ConnectionChanged);
        }

        Ok(self
            .session
            .source
            .stream_headers(url)?
            .into_iter()
            .map(|(name, value)| RequestHeader { name, value })
            .collect())
    }
}

pub struct TunedChannel {
    pub channels: Vec<ChannelEntry>,
    pub selected: usize,
    pub programme: Option<TvProgramme>,
    pub access: LiveStreamAccess,
    pub stream: LiveStream,
}

impl TunedChannel {
    pub fn release(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        self.stream.tuner.release()
    }

    pub fn take_tuner(self) -> TunerLease {
        self.stream.tuner
    }
}

pub fn live_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs().try_into().unwrap_or(i64::MAX))
}

impl App {
    pub fn live_tv_enabled(&self) -> bool {
        self.preference::<LiveTvSettings>()
            .is_ok_and(|settings| settings.enabled)
    }

    pub async fn set_live_tv_enabled(
        &self,
        profile: ProfileId,
        enabled: bool,
    ) -> Result<(), ProfilePreferenceError> {
        self.set_preference(profile, LiveTvSettings { enabled })
            .await
    }

    pub async fn live_channels(&self) -> Result<Vec<ChannelEntry>, LiveTvError> {
        let (channels, failures) = self.live_channel_snapshot().await?;

        if channels.is_empty()
            && let Some(failure) = failures.into_iter().next()
        {
            return Err(failure.error.into());
        }

        Ok(channels)
    }

    async fn live_channel_snapshot(
        &self,
    ) -> Result<(Vec<ChannelEntry>, Vec<TvFailure>), LiveTvError> {
        let favourites: ChannelFavourites = self.preference()?;
        let (media, profile) = self.live_media_profile()?;
        let owner = profile.clone();

        Ok(profile
            .run(async move {
                owner.restore(&media).await?;

                let sessions = owner
                    .sessions()
                    .into_iter()
                    .filter(|session| session.source.live_tv().is_some());
                let mut fetches = stream::iter(sessions)
                    .map(|session| async move {
                        let result = match session.source.live_tv() {
                            Some(live) => live.channels().await.map_err(MediaError::from),
                            None => Err(capability(&session, "live TV")),
                        };

                        (session.id.clone(), result)
                    })
                    .buffered(4);
                let mut channels = Vec::new();
                let mut failures = Vec::new();

                while let Some((server, result)) = fetches.next().await {
                    match result {
                        Ok(rows) => channels.extend(rows.into_iter().map(|channel| {
                            let key = ChannelKey {
                                server: server.clone(),
                                channel: channel.id.clone(),
                            };

                            ChannelEntry {
                                favourite: favourites.0.contains(&key),
                                key,
                                channel,
                            }
                        })),
                        Err(error) => failures.push(TvFailure { server, error }),
                    }
                }

                channels.sort_by(|left, right| {
                    channel_number(&left.channel)
                        .cmp(&channel_number(&right.channel))
                        .then_with(|| left.channel.number.cmp(&right.channel.number))
                        .then_with(|| left.channel.name.cmp(&right.channel.name))
                        .then_with(|| left.key.cmp(&right.key))
                });

                Ok((channels, failures))
            })
            .await?)
    }

    pub async fn live_guide(&self, range: GuideRange) -> Result<Guide, LiveTvError> {
        let (channels, mut failures) = self.live_channel_snapshot().await?;
        let (_, profile) = self.live_media_profile()?;
        let owner = profile.clone();

        Ok(profile
            .run(async move {
                let sessions = owner
                    .sessions()
                    .into_iter()
                    .filter(|session| session.source.live_tv().is_some());
                let mut fetches = stream::iter(sessions)
                    .map(|session| {
                        let lineup: Vec<_> = channels
                            .iter()
                            .filter(|entry| entry.key.server == session.id)
                            .map(|entry| entry.channel.clone())
                            .collect();

                        async move {
                            let result = match session.source.live_tv() {
                                Some(live) if !lineup.is_empty() => {
                                    live.guide(&lineup, range).await.map_err(MediaError::from)
                                }
                                _ => Ok(Vec::new()),
                            };

                            (session.id.clone(), result)
                        }
                    })
                    .buffered(4);
                let mut airings = Vec::new();

                while let Some((server, result)) = fetches.next().await {
                    match result {
                        Ok(rows) => airings.extend(rows.into_iter().map(|value| DvrEntry {
                            server: server.clone(),
                            value,
                        })),
                        Err(error) => failures.push(TvFailure { server, error }),
                    }
                }

                drop(fetches);

                Ok(Guide::new(range, channels, airings, failures))
            })
            .await?)
    }

    pub async fn set_live_favourite(
        &self,
        key: ChannelKey,
        favourite: bool,
    ) -> Result<(), LiveTvError> {
        let expected = self
            .active_profile()
            .ok_or(ProfilePreferenceError::Profile(
                ProfileError::NoActiveProfile,
            ))?
            .id;
        let _switch = self.profile_switch.lock().await;
        let current = self
            .active_profile()
            .ok_or(ProfilePreferenceError::Profile(
                ProfileError::NoActiveProfile,
            ))?;

        if expected != current.id {
            return Err(LiveTvError::ProfileChanged);
        }

        let store = self.scope.store();

        tokio::task::spawn_blocking(move || -> Result<(), akaru_store::StoreError> {
            let write = store.write()?;
            let mut table = write.open(&ChannelFavourites::TABLE)?;

            let mut favourites = table.get(expected.as_str())?.unwrap_or_default();

            if favourite {
                favourites.0.insert(key);
            } else {
                favourites.0.remove(&key);
            }

            table.insert(expected.as_str(), &favourites)?;
            drop(table);

            write.commit()
        })
        .await
        .map_err(MediaError::Worker)?
        .map_err(MediaError::Store)?;

        Ok(())
    }

    pub async fn tune_live_link(&self, link: LiveLink) -> Result<TunedChannel, LiveTvError> {
        let channels = self.live_channels().await?;
        let mut available = Vec::new();
        let mut indexes = Vec::new();

        for (index, entry) in channels.iter().enumerate() {
            if link
                .server
                .as_ref()
                .is_none_or(|server| server == &entry.key.server)
            {
                available.push(LiveChannel {
                    key: entry.key.channel.as_str().to_owned(),
                    identifier: entry.channel.identifier.clone(),
                    number: entry.channel.number.clone(),
                    call_sign: Some(entry.channel.name.clone()),
                });
                indexes.push(index);
            }
        }

        let channel = link
            .select_channel(&available)
            .ok_or(LiveTvError::ChannelNotFound)?;
        let selected = available
            .iter()
            .position(|candidate| std::ptr::eq(candidate, channel))
            .map(|index| indexes[index])
            .ok_or(LiveTvError::ChannelNotFound)?;

        self.tune_live_channel(channels, selected).await
    }

    pub async fn tune_live_channel(
        &self,
        channels: Vec<ChannelEntry>,
        selected: usize,
    ) -> Result<TunedChannel, LiveTvError> {
        let entry = channels
            .get(selected)
            .ok_or(LiveTvError::ChannelNotFound)?
            .clone();
        let (media, profile) = self.live_media_profile()?;
        let owner = profile.clone();

        Ok(profile
            .run(async move {
                owner.restore(&media).await?;

                let session = owner.session(&entry.key.server)?;
                let live = session
                    .source
                    .live_tv()
                    .ok_or_else(|| capability(&session, "live TV"))?;
                let now = live_timestamp();
                let range = GuideRange {
                    start: now,
                    end: now + 1,
                };

                let (stream, programmes) = tokio::join!(
                    live.tune(&entry.key.channel),
                    live.guide(std::slice::from_ref(&entry.channel), range),
                );
                let stream = stream?;
                let endpoint = session.endpoint().ok_or(MediaError::ConnectionChanged)?;
                let programme = programmes
                    .ok()
                    .and_then(|rows| rows.into_iter().find(|row| row.airtime.contains(now)));

                Ok(TunedChannel {
                    channels,
                    selected,
                    programme,
                    access: LiveStreamAccess { session, endpoint },
                    stream,
                })
            })
            .await?)
    }

    pub async fn live_dvr(&self) -> Result<DvrSnapshot, LiveTvError> {
        let (media, profile) = self.live_media_profile()?;
        let owner = profile.clone();

        Ok(profile
            .run(async move {
                owner.restore(&media).await?;

                let sessions = owner
                    .sessions()
                    .into_iter()
                    .filter(|session| session.source.dvr().is_some());
                let mut fetches = stream::iter(sessions)
                    .map(|session| async move {
                        let dvr = session.source.dvr()?;
                        let live = session.source.live_tv()?;

                        match live.channels().await {
                            Ok(channels) if channels.is_empty() => None,
                            Ok(_) => {
                                let (recordings, rules) =
                                    tokio::join!(dvr.recordings(), dvr.rules());

                                Some((session.id.clone(), recordings, rules))
                            }
                            Err(error) => Some((session.id.clone(), Err(error), Ok(Vec::new()))),
                        }
                    })
                    .buffered(4);
                let mut snapshot = DvrSnapshot::default();

                while let Some(result) = fetches.next().await {
                    let Some((server, recordings, rules)) = result else {
                        continue;
                    };

                    append_dvr(
                        &mut snapshot.recordings,
                        &mut snapshot.failures,
                        &server,
                        recordings,
                    );
                    append_dvr(&mut snapshot.rules, &mut snapshot.failures, &server, rules);
                }

                Ok(snapshot)
            })
            .await?)
    }

    pub async fn live_recording_options(
        &self,
        programme: DvrEntry<TvProgramme>,
    ) -> Result<Vec<RecordingTemplate>, LiveTvError> {
        let session = self.dvr_session(&programme.server).await?;
        let dvr = session
            .source
            .dvr()
            .ok_or_else(|| capability(&session, "DVR"))?;

        Ok(dvr
            .recording_options(&programme.value)
            .await
            .map_err(MediaError::from)?)
    }

    pub async fn record_live_programme(
        &self,
        programme: DvrEntry<TvProgramme>,
        mode: RecordingMode,
        edits: RecordingEdits,
    ) -> Result<(), LiveTvError> {
        let session = self.dvr_session(&programme.server).await?;
        let dvr = session
            .source
            .dvr()
            .ok_or_else(|| capability(&session, "DVR"))?;

        Ok(dvr
            .record(&programme.value, mode, &edits)
            .await
            .map_err(MediaError::from)?)
    }

    pub async fn edit_live_rule(
        &self,
        rule: DvrEntry<ServerItemId>,
        edits: RecordingEdits,
    ) -> Result<(), LiveTvError> {
        let session = self.dvr_session(&rule.server).await?;
        let dvr = session
            .source
            .dvr()
            .ok_or_else(|| capability(&session, "DVR"))?;

        Ok(dvr
            .update_rule(&rule.value, &edits)
            .await
            .map_err(MediaError::from)?)
    }

    pub async fn delete_live_rule(&self, rule: DvrEntry<ServerItemId>) -> Result<(), LiveTvError> {
        let session = self.dvr_session(&rule.server).await?;
        let dvr = session
            .source
            .dvr()
            .ok_or_else(|| capability(&session, "DVR"))?;

        Ok(dvr
            .remove_rule(&rule.value)
            .await
            .map_err(MediaError::from)?)
    }

    pub async fn remove_live_recording(
        &self,
        recording: DvrEntry<TvRecording>,
    ) -> Result<(), LiveTvError> {
        let session = self.dvr_session(&recording.server).await?;
        let dvr = session
            .source
            .dvr()
            .ok_or_else(|| capability(&session, "DVR"))?;
        let id = &recording.value.id;

        let result = if recording.value.state == RecordingState::Recorded {
            dvr.delete_recording(id).await
        } else {
            dvr.cancel_recording(id).await
        };

        Ok(result.map_err(MediaError::from)?)
    }

    async fn dvr_session(&self, server: &ServerId) -> Result<Arc<ServerSession>, LiveTvError> {
        let (media, profile) = self.live_media_profile()?;
        let owner = profile.clone();
        let server = server.clone();

        Ok(profile
            .run(async move {
                owner.restore(&media).await?;

                owner.session(&server)
            })
            .await?)
    }

    fn live_media_profile(
        &self,
    ) -> Result<(Arc<crate::media::Media>, Arc<MediaProfile>), LiveTvError> {
        if self.downloads.is_offline_mode() {
            return Err(LiveTvError::Offline);
        }

        Ok(self.media_profile()?)
    }
}

fn channel_number(channel: &TvChannel) -> (u32, u32) {
    let Some(number) = &channel.number else {
        return (u32::MAX, u32::MAX);
    };
    let (main, sub) = number.split_once(['.', '-']).unwrap_or((number, "0"));

    (
        main.parse().unwrap_or(u32::MAX),
        sub.parse().unwrap_or(u32::MAX),
    )
}

fn append_dvr<T>(
    target: &mut Vec<DvrEntry<T>>,
    failures: &mut Vec<TvFailure>,
    server: &ServerId,
    result: akaru_servers::ServerResult<Vec<T>>,
) {
    match result {
        Ok(values) => target.extend(values.into_iter().map(|value| DvrEntry {
            server: server.clone(),
            value,
        })),
        Err(error) => failures.push(TvFailure {
            server: server.clone(),
            error: error.into(),
        }),
    }
}
