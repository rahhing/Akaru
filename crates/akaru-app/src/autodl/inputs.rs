use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use akaru_anilist::{ListScope, MediaKind};
use akaru_autodl::{
    Airing, Decision, EpisodeSelection, EvaluationContext, Release, Rule, Settings,
};
use akaru_calendar::{CalendarEntry, TimeRange};
use akaru_ext_seanime::{
    ExtensionKind, SeanimeProvider,
    types::{AnimeSearchOptions, AnimeSmartSearchOptions, AnimeTorrent, Media, ProviderSettings},
};
use akaru_net::{ClientProfile, ScopedClient};
use akaru_types::{EpisodeRef, ProfileId, Timestamp, TitleKey};
use futures_util::future::join_all;

use crate::{
    App,
    autodl::{AutoDownloadError, feed_secret, validate_rule},
    streaming::StreamingSource,
};

const DAY: i64 = 86_400_000;

pub(super) struct AiringCache {
    profile: ProfileId,
    fetched: Instant,
    entries: HashMap<TitleKey, Vec<Airing>>,
    totals: HashMap<TitleKey, u32>,
}

pub(super) struct Inputs {
    candidates: Vec<Candidate>,
    providers: HashMap<String, SeanimeProvider>,
}

struct Candidate {
    release: Release,
    rule_id: Option<u64>,
    source: Source,
}

enum Source {
    Rss(String),
    Extension(Box<AnimeTorrent>),
}

impl Inputs {
    pub(super) fn for_rule(&self, id: u64) -> Vec<Release> {
        self.candidates
            .iter()
            .filter(|candidate| candidate.rule_id.is_none_or(|rule| rule == id))
            .map(|candidate| candidate.release.clone())
            .collect()
    }

    pub(super) async fn source(&self, id: u64, release: &Release) -> Option<String> {
        for candidate in &self.candidates {
            if &candidate.release != release || candidate.rule_id.is_some_and(|rule| rule != id) {
                continue;
            }

            match &candidate.source {
                Source::Rss(source) => return Some(source.clone()),
                Source::Extension(torrent) => {
                    if usable_source(&torrent.magnet_link) {
                        return Some(torrent.magnet_link.clone());
                    }
                    if let Some(provider) = self.providers.get(&release.provider)
                        && let Ok(magnet) = provider.torrent_magnet_link(torrent).await
                        && usable_source(&magnet)
                    {
                        return Some(magnet);
                    }
                    if usable_source(&torrent.download_url) {
                        return Some(torrent.download_url.clone());
                    }
                    if torrent.info_hash.len() == 40
                        && torrent
                            .info_hash
                            .bytes()
                            .all(|byte| byte.is_ascii_hexdigit())
                    {
                        return Some(format!("magnet:?xt=urn:btih:{}", torrent.info_hash));
                    }
                }
            }
        }

        None
    }
}

fn usable_source(source: &str) -> bool {
    source.starts_with("magnet:?")
        || source.starts_with("https://")
        || source.starts_with("http://")
}

impl App {
    pub async fn simulate_auto_download_rule(
        &self,
        rule: &Rule,
    ) -> Result<Vec<Decision>, AutoDownloadError> {
        validate_rule(rule)?;

        if self.is_offline_mode() || self.synthetic_catalog {
            return Err(AutoDownloadError::Offline);
        }

        let profile = self.autodl_profile()?;
        let snapshot = self.auto_download_snapshot()?;
        let selected = match rule.profile {
            Some(id) => Some(
                snapshot
                    .configuration
                    .profiles
                    .iter()
                    .find(|profile| profile.id == id)
                    .ok_or(AutoDownloadError::UnknownScoringProfile)?,
            ),
            None => None,
        };
        let airings = self.autodl_airing_cache(&profile).await?;

        let context = self.autodl_context(&profile, rule, &airings, Timestamp::now());
        let inputs = self
            .autodl_inputs(&profile, &snapshot.settings, &[rule])
            .await?;

        self.autodl_ensure(&profile)?;

        Ok(akaru_autodl::evaluate(
            rule,
            selected,
            &inputs.for_rule(rule.id),
            context,
        ))
    }

    pub(super) async fn autodl_airing_cache(
        &self,
        owner: &ProfileId,
    ) -> Result<HashMap<TitleKey, Vec<Airing>>, AutoDownloadError> {
        let mut cache = self.autodl.airings.lock().await;

        if let Some(cache) = cache.as_ref()
            && &cache.profile == owner
            && cache.fetched.elapsed() < Duration::from_secs(900)
        {
            return Ok(cache.entries.clone());
        }

        let now = Timestamp::now().unix_millis();
        let range = TimeRange::new(
            Timestamp::from_unix_millis(now - DAY),
            Timestamp::from_unix_millis(now + 7 * DAY),
        );
        let result = self.autodl_airings(range).await;

        self.autodl_ensure(owner)?;

        if result.is_err()
            && let Some(cache) = cache.as_ref()
            && &cache.profile == owner
        {
            return Ok(cache.entries.clone());
        }

        let mut entries: HashMap<TitleKey, Vec<Airing>> = HashMap::new();
        let mut totals = HashMap::new();

        for entry in result.unwrap_or_default() {
            let CalendarEntry {
                anilist_id: Some(id),
                air_time,
                episode_number,
                total_episodes,
                ..
            } = entry
            else {
                continue;
            };
            let key = TitleKey::AniList(id);

            if let Some(total) = total_episodes {
                totals.insert(key.clone(), total);
            }

            entries.entry(key).or_default().push(Airing {
                time: air_time,
                episode: episode_number,
            });
        }

        *cache = Some(AiringCache {
            profile: owner.clone(),
            fetched: Instant::now(),
            entries: entries.clone(),
            totals,
        });

        Ok(entries)
    }

    pub(super) fn autodl_context(
        &self,
        owner: &ProfileId,
        rule: &Rule,
        airings: &HashMap<TitleKey, Vec<Airing>>,
        now: Timestamp,
    ) -> EvaluationContext {
        let ani_id = match rule.title {
            TitleKey::AniList(id) => Some(id),
            _ => self.catalog_links(&rule.title).anilist,
        };
        let key = ani_id.map_or_else(|| rule.title.clone(), TitleKey::AniList);
        let airings = airings.get(&key);
        let tracking = ani_id.and_then(|id| {
            let snapshot = self
                .tracking()
                .ok()?
                .anilist()
                .ok()?
                .snapshot(ListScope::Account, MediaKind::Anime)
                .ok()?;

            snapshot
                .entries
                .into_iter()
                .find(|entry| entry.key.id == id)
        });
        let latest = airings
            .into_iter()
            .flatten()
            .filter(|airing| airing.time <= now)
            .map(|airing| airing.episode)
            .max();

        let episode_count = tracking
            .as_ref()
            .and_then(|entry| entry.media.as_ref()?.episodes)
            .or_else(|| {
                let cache = self.autodl.airings.try_lock().ok()?;

                cache.as_ref()?.totals.get(&key).copied()
            });
        let mut next = tracking
            .and_then(|entry| entry.progress.checked_add(1))
            .or(latest)
            .unwrap_or(1);

        if rule.episodes == EpisodeSelection::Next {
            let store = self.scope.store();
            let queue = akaru_autodl::Repository::new(&store, owner)
                .queue()
                .unwrap_or_default();

            let local = self
                .local_profile()
                .and_then(|profile| profile.visible_files(Some(&rule.title)))
                .unwrap_or_default();
            let downloaded = self.downloads.list_for_profile(owner).unwrap_or_default();

            while queue.iter().any(|item| item.hint.title == rule.title
                && matches!(item.state, akaru_autodl::QueueState::Finished | akaru_autodl::QueueState::Preparing | akaru_autodl::QueueState::Running(_))
                && matches!(item.hint.episodes, akaru_autodl::MatchedEpisodes::Single { episode: EpisodeRef::Main { number }, .. } if number == next))
                || downloaded.iter().any(|job| job.canonical_title.as_ref() == Some(&rule.title)
                    && job.state == akaru_downloads::DownloadState::Completed
                    && job.canonical_episode.as_ref() == Some(&EpisodeRef::Main { number: next }))
                || local.iter().any(|file| Self::file_belongs_to_episode(file, &rule.title, &EpisodeRef::Main { number: next }))
            {
                let Some(number) = next.checked_add(1) else { break };

                next = number;
            }
        }

        EvaluationContext {
            now,
            next_episode: Some(next),
            aired_at: airings
                .into_iter()
                .flatten()
                .find(|airing| airing.episode == next)
                .map(|airing| airing.time),
            episode_count,
        }
    }

    pub(super) async fn autodl_inputs(
        &self,
        owner: &ProfileId,
        settings: &Settings,
        rules: &[&Rule],
    ) -> Result<Inputs, AutoDownloadError> {
        let selected = |id: &str| {
            rules.iter().any(|rule| {
                rule.providers.is_empty() || rule.providers.iter().any(|provider| provider == id)
            })
        };
        let extensions = self.extensions()?;
        let installed = self.streaming_providers(StreamingSource::Torrent)?;

        let installed: Vec<_> = installed
            .into_iter()
            .filter(|provider| selected(&provider.id))
            .collect();
        let feeds: Vec<_> = settings
            .feeds
            .iter()
            .filter(|feed| selected(&feed.provider()))
            .collect();

        if installed.is_empty() && feeds.is_empty() {
            return Err(AutoDownloadError::SourcesRequired);
        }

        let client = ScopedClient::new(ClientProfile {
            max_body_bytes: 4 * 1024 * 1024,
            ..ClientProfile::default()
        })
        .map_err(AutoDownloadError::Network)?;
        let contexts = self.autodl_airing_cache(owner).await?;
        let queries: Vec<_> = rules
            .iter()
            .map(|rule| {
                (
                    *rule,
                    self.autodl_context(owner, rule, &contexts, Timestamp::now()),
                )
            })
            .collect();

        let providers = join_all(installed.iter().map(|provider| {
            extensions.streaming_provider(
                &provider.id,
                ExtensionKind::AnimeTorrentProvider,
                provider.revision,
            )
        }));
        let feed_jobs = join_all(feeds.iter().map(|feed| {
            let client = &client;

            async move {
                let id = feed_secret(owner, feed.id).ok()?;
                let secret = self.streaming.secrets.get(&id).ok()??;
                let url = std::str::from_utf8(secret.expose()).ok()?;

                akaru_autodl::read_feed(client, &feed.provider(), url)
                    .await
                    .ok()
            }
        }));

        let (providers, feeds) = tokio::join!(providers, feed_jobs);
        let providers: HashMap<_, _> = installed
            .into_iter()
            .zip(providers)
            .filter_map(|(installed, result)| Some((installed.id, result.ok()?)))
            .collect();
        let provider_jobs = join_all(providers.iter().map(|(id, provider)| {
            let queries = &queries;

            async move {
                let mut found = false;
                let mut candidates = Vec::new();

                if let Ok(releases) = provider.latest_torrents().await {
                    found = true;
                    candidates.extend(provider_candidates(id, None, releases));
                }

                for (rule, context) in queries {
                    if !rule.providers.is_empty() && !rule.providers.contains(id) {
                        continue;
                    }
                    if let Some(releases) = targeted(provider, rule, *context).await {
                        found = true;
                        candidates.extend(provider_candidates(id, Some(rule.id), releases));
                    }
                }

                found.then_some(candidates)
            }
        }))
        .await;

        let found = feeds.iter().any(Option::is_some) || provider_jobs.iter().any(Option::is_some);

        if !found {
            return Err(AutoDownloadError::SourcesFailed);
        }

        let candidates = feeds
            .into_iter()
            .flatten()
            .flatten()
            .map(|item| Candidate {
                release: item.release,
                rule_id: None,
                source: Source::Rss(item.source),
            })
            .chain(provider_jobs.into_iter().flatten().flatten())
            .collect();

        Ok(Inputs {
            candidates,
            providers,
        })
    }
}

fn provider_candidates(
    id: &str,
    rule_id: Option<u64>,
    releases: Vec<AnimeTorrent>,
) -> impl Iterator<Item = Candidate> + '_ {
    releases.into_iter().map(move |torrent| Candidate {
        release: Release::from_provider(id, &torrent),
        rule_id,
        source: Source::Extension(Box::new(torrent)),
    })
}

async fn targeted(
    provider: &SeanimeProvider,
    rule: &Rule,
    context: EvaluationContext,
) -> Option<Vec<AnimeTorrent>> {
    let media = Media {
        id: match rule.title {
            TitleKey::AniList(id) => i64::from(id.get()),
            _ => 0,
        },
        english_title: rule.aliases.first().cloned(),
        romaji_title: rule.name.clone(),
        absolute_season_offset: -i64::from(rule.offset),
        episode_count: context.episode_count.map_or(0, i64::from),
        synonyms: rule.aliases.clone(),
        ..Media::default()
    };
    let number = match rule.episodes {
        EpisodeSelection::Next => context.next_episode,
        EpisodeSelection::Exact(number) => Some(number),
        _ => None,
    };
    let settings = provider.settings().await.ok();

    if let Some(ProviderSettings::AnimeTorrentProvider(settings)) = settings
        && settings.can_smart_search
        && (number.is_some() || rule.episodes == EpisodeSelection::Batches)
        && let Ok(releases) = provider
            .smart_search_torrents(&AnimeSmartSearchOptions {
                media: media.clone(),
                query: rule.name.clone(),
                batch: rule.episodes == EpisodeSelection::Batches,
                episode_number: number.map_or(0, i64::from),
                ..AnimeSmartSearchOptions::default()
            })
            .await
        && !releases.is_empty()
    {
        return Some(releases);
    }

    provider
        .search_torrents(&AnimeSearchOptions {
            media,
            query: rule.name.clone(),
        })
        .await
        .ok()
}
