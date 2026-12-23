use std::collections::{BTreeMap, HashSet};

use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};

use super::{App, StreamingEpisode, StreamingError, StreamingSource, TorrentQuery, TorrentRelease};
use crate::{AniListId, context::ProfilePreference};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ProviderPins(BTreeMap<u32, Vec<String>>);

impl Record for ProviderPins {}

impl ProfilePreference for ProviderPins {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("title_torrent_providers_v1");
}

impl App {
    /// Stable extension IDs: primary first, then any explicitly selected additional providers.
    pub fn title_torrent_providers(&self, id: AniListId) -> Result<Vec<String>, StreamingError> {
        let mut pins: ProviderPins = self.preference()?;
        Ok(pins.0.remove(&id.get()).unwrap_or_default())
    }

    pub async fn set_title_torrent_providers(
        &self,
        id: AniListId,
        mut ids: Vec<String>,
    ) -> Result<(), StreamingError> {
        let profile = self.streaming_profile()?;
        let _guard = self.streaming.torrent_preferences.lock().await;
        if self.streaming_profile()? != profile {
            return Err(StreamingError::ProfileChanged);
        }
        let mut pins: ProviderPins = self.preference()?;
        if ids.is_empty() {
            pins.0.remove(&id.get());
        } else {
            let enabled = self.streaming_providers(StreamingSource::Torrent)?;
            if ids
                .iter()
                .any(|id| !enabled.iter().any(|provider| provider.id == *id))
            {
                return Err(StreamingError::ProviderUnavailable);
            }
            let mut seen = HashSet::new();
            ids.retain(|id| seen.insert(id.clone()));
            pins.0.insert(id.get(), ids);
        }
        self.set_preference(profile, pins).await?;
        Ok(())
    }

    pub(in crate::streaming) async fn automatic_torrent_releases(
        &self,
        episode: &StreamingEpisode,
        debrid: bool,
    ) -> Result<Vec<TorrentRelease>, StreamingError> {
        self.ensure_streaming_online()?;
        let id = AniListId::new(episode.title_id()?);
        let mut ids = self.title_torrent_providers(id)?.into_iter();
        let primary = if let Some(pinned) = ids.next() {
            pinned
        } else {
            let preferred = self.settings()?.streaming.torrent_provider;
            if !preferred.is_empty() {
                preferred
            } else {
                self.streaming_providers(StreamingSource::Torrent)?
                    .into_iter()
                    .next()
                    .ok_or(StreamingError::NoTorrentProviders)?
                    .id
            }
        };
        let mut releases = self
            .search_torrent_releases(
                episode,
                TorrentQuery {
                    provider: Some(primary),
                    additional_providers: ids.collect(),
                    ..Default::default()
                },
            )
            .await?;
        releases.retain(|release| release.automatic_candidate(episode, debrid));
        Ok(releases)
    }
}

#[cfg(test)]
mod tests {
    use super::ProviderPins;
    use crate::context::ProfilePreference;

    #[test]
    fn the_pin_table_keeps_its_stored_name() {
        assert_eq!(ProviderPins::TABLE.name(), "title_torrent_providers_v1");
    }
}
