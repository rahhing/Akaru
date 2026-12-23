use std::{future::Future, time::Duration};

use akaru_images::{CachedImage, ImageSize, LoadError};
use akaru_servers::Token;
use akaru_store::ReadCache;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use super::{Media, model::MediaError};
use crate::{ProfileId, SecretId, ServerError};

const PLEX_DISCOVER_FRESH: Duration = Duration::from_secs(30 * 60);
pub(super) const PLEX_DISCOVER_STALE: Duration = Duration::from_secs(7 * 86400);

pub(super) fn plex_discover_secret(profile: &ProfileId) -> Result<SecretId, MediaError> {
    Ok(SecretId::new(format!(
        "plex-discover/{}",
        profile.as_str()
    ))?)
}

impl Media {
    pub(crate) fn plex_discover_token(
        &self,
        profile: &ProfileId,
    ) -> Result<Option<Token>, MediaError> {
        let fallback = self.plex_token(profile)?;

        if fallback.is_none() {
            return Ok(None);
        }
        Ok(self
            .vault
            .secrets
            .get(&plex_discover_secret(profile)?)?
            .and_then(|saved| std::str::from_utf8(saved.expose()).ok().map(str::to_owned))
            .or(fallback)
            .map(Token::new))
    }
}

impl crate::App {
    pub async fn plex_discover_feed(
        &self,
    ) -> Result<Option<Vec<akaru_plex::DiscoverHub>>, MediaError> {
        self.load_plex_discover(false, false)
            .await
            .map(|result| result.map(|(hubs, _)| hubs))
    }

    pub async fn load_plex_discover(
        &self,
        refresh: bool,
        offline: bool,
    ) -> Result<Option<(Vec<akaru_plex::DiscoverHub>, bool)>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let id = &profile.profile.profile().id;
        let _fetch = media.plex_discover_fetch.lock().await;

        if profile.profile.cancellation().is_cancelled() {
            return Err(MediaError::ConnectionChanged);
        }

        let Some(token) = media.plex_discover_token(id)? else {
            return Ok(None);
        };
        let key = plex_discover_cache_key(id, &token);
        read_plex_feed(
            &media.plex_discover_cache,
            &key,
            refresh,
            offline,
            || async {
                let services = media.services(&profile.scope).await?;
                let result = tokio::time::timeout(
                    Duration::from_secs(25),
                    services.plex.discover_feed(&token),
                )
                .await
                .unwrap_or(Err(ServerError::Timeout));

                if profile.profile.cancellation().is_cancelled()
                    || media
                        .plex_discover_token(id)?
                        .is_none_or(|current| plex_discover_cache_key(id, &current) != key)
                {
                    return Err(MediaError::ConnectionChanged);
                }
                result.map_err(MediaError::from)
            },
        )
        .await
    }

    pub async fn plex_discover_artwork(&self, path: &str) -> Result<Option<Vec<u8>>, MediaError> {
        let (media, profile) = self.media_profile()?;

        let Some(token) = media.plex_discover_token(&profile.profile.profile().id)? else {
            return Ok(None);
        };
        let services = media.services(&profile.scope).await?;
        Ok(Some(services.plex.discover_artwork(&token, path).await?))
    }

    pub async fn plex_discover_image(
        &self,
        path: &str,
        size: ImageSize,
        offline: bool,
    ) -> Result<Option<CachedImage>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let id = &profile.profile.profile().id;

        let Some(token) = media.plex_discover_token(id)? else {
            return Ok(None);
        };
        let namespace = plex_discover_cache_key(id, &token);

        let image = media
            .images
            .load(&["plex-discover-v1", &namespace], path, size, || async {
                if offline {
                    return Err(MediaError::Server(ServerError::Connect));
                }

                let services = media.services(&profile.scope).await?;
                Ok::<_, MediaError>(services.plex.fetch_discover_artwork(&token, path).await?)
            })
            .await;
        match image {
            Ok(image) => Ok(Some(image)),
            Err(LoadError::Fetch(MediaError::Server(ServerError::Connect))) if offline => Ok(None),
            Err(LoadError::Fetch(error)) => Err(error),
            Err(LoadError::Image(error)) => Err(error.into()),
        }
    }
}

fn plex_discover_cache_key(profile: &ProfileId, token: &Token) -> String {
    let fingerprint = Sha256::digest(token.reveal().as_bytes());
    format!(
        "{}:{}",
        profile.as_str(),
        URL_SAFE_NO_PAD.encode(fingerprint)
    )
}

fn cached_plex_feed(
    cache: &ReadCache,
    key: &str,
    max_age: Duration,
) -> Option<Vec<akaru_plex::DiscoverHub>> {
    let bytes = cache.get(key, max_age)?;
    serde_json::from_slice(&bytes).ok()
}

async fn read_plex_feed<F>(
    cache: &ReadCache,
    key: &str,
    refresh: bool,
    offline: bool,
    fetch: impl FnOnce() -> F,
) -> Result<Option<(Vec<akaru_plex::DiscoverHub>, bool)>, MediaError>
where
    F: Future<Output = Result<Vec<akaru_plex::DiscoverHub>, MediaError>>,
{
    let cached = |age| cached_plex_feed(cache, key, age);

    if offline {
        return Ok(cached(PLEX_DISCOVER_STALE).map(|hubs| (hubs, true)));
    }
    if !refresh && let Some(hubs) = cached(PLEX_DISCOVER_FRESH) {
        return Ok(Some((hubs, false)));
    }
    match fetch().await {
        Ok(hubs) => {
            if !hubs.is_empty()
                && let Ok(json) = serde_json::to_vec(&hubs)
            {
                cache.put(key, json);
            }
            Ok(Some((hubs, false)))
        }
        Err(MediaError::Server(error))
            if !refresh
                && (error.is_transient_transport()
                    || matches!(
                        error,
                        ServerError::Status {
                            code: 429 | 500..=599
                        }
                    )) =>
        {
            cached(PLEX_DISCOVER_STALE)
                .map(|hubs| Some((hubs, true)))
                .ok_or_else(|| error.into())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod plex_cache_tests {
    use std::sync::Arc;

    use akaru_plex::DiscoverHub;
    use akaru_servers::Token;
    use akaru_store::{ReadCache, Store};

    use super::{PLEX_DISCOVER_STALE, plex_discover_cache_key, read_plex_feed};
    use crate::{MediaError, ProfileId, ServerError};

    #[tokio::test]
    async fn plex_discover_reuses_saved_feeds_and_refreshes_only_the_selected_account() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.redb");
        let open = || {
            ReadCache::new(
                Arc::new(Store::open(&path).unwrap()),
                "test_feed_rows",
                "test_feed_index",
                PLEX_DISCOVER_STALE,
                4096,
            )
        };
        let profile = ProfileId::new("one");
        let old_account = plex_discover_cache_key(&profile, &Token::new("test-token-one"));
        let new_account = plex_discover_cache_key(&profile, &Token::new("test-token-two"));
        let different_profile =
            plex_discover_cache_key(&ProfileId::new("two"), &Token::new("test-token-one"));

        assert!(!old_account.contains("test-token-one"));

        let fetch = |name: &str| {
            std::future::ready(Ok(vec![DiscoverHub {
                name: name.into(),
                titles: Vec::new(),
            }]))
        };
        let unexpected = || async { panic!("saved or offline Plex feed must not make a request") };

        {
            let cache = open();

            read_plex_feed(&cache, &old_account, false, false, || fetch("saved"))
                .await
                .unwrap();
        }

        let cache = open();
        let saved = read_plex_feed(&cache, &old_account, false, false, unexpected)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(saved.0[0].name, "saved");
        assert!(!saved.1);

        for key in [&new_account, &different_profile] {
            assert!(
                read_plex_feed(&cache, key, false, true, unexpected)
                    .await
                    .unwrap()
                    .is_none()
            );
        }

        let refreshed = read_plex_feed(&cache, &old_account, true, false, || fetch("updated"))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(refreshed.0[0].name, "updated");

        let error = read_plex_feed(&cache, &old_account, true, false, || async {
            Err(MediaError::from(ServerError::Timeout))
        })
        .await;

        assert!(matches!(
            error,
            Err(MediaError::Server(ServerError::Timeout))
        ));

        let offline = read_plex_feed(&cache, &old_account, false, true, unexpected)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(offline.0[0].name, "updated");
        assert!(offline.1);
    }
}
