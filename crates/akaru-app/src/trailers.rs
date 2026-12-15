use std::{
    collections::HashSet,
    fmt,
    sync::{Arc, Weak},
    time::Duration,
};

use akaru_servers::{LocalTrailer, ServerSession};
use url::Url;

use crate::{
    App, Availability, Card, MediaError, RequestHeader, ServerItemId, TitleKey, media::MediaProfile,
};

const MAX_TRAILERS: usize = 12;

/// A direct local extra bound to the session that listed it. The stream is
/// never serialized or included in page/debug output.
#[derive(Clone)]
pub struct Trailer {
    pub key: TitleKey,
    pub title: String,
    pub duration: Option<Duration>,
    source: Arc<Source>,
}

struct Source {
    media: Weak<crate::media::Media>,
    owner: Weak<MediaProfile>,
    session: Weak<ServerSession>,
    endpoint: Url,
    stream: Url,
}

impl fmt::Debug for Trailer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Trailer")
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Trailer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
    }
}
impl Eq for Trailer {}

impl Trailer {
    /// Resolve only for the active profile, immediately before relay setup.
    pub fn stream_for(&self, app: &App) -> Result<&Url, MediaError> {
        let (_, owner) = app.media_profile()?;
        if app.is_offline_mode() || !self.source.owner.ptr_eq(&Arc::downgrade(&owner)) {
            return Err(MediaError::ConnectionChanged);
        }
        self.headers(&self.source.stream)?;
        Ok(&self.source.stream)
    }

    pub fn headers(&self, target: &Url) -> Result<Vec<RequestHeader>, MediaError> {
        let owner = self
            .source
            .owner
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;
        let session = self
            .source
            .session
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;
        let media = self
            .source
            .media
            .upgrade()
            .ok_or(MediaError::ConnectionChanged)?;
        check_owner(&media, &owner)?;
        owner.ensure_current(&session)?;
        if session.endpoint().as_ref() != Some(&self.source.endpoint)
            || !safe_url(&self.source.endpoint, target)
        {
            return Err(MediaError::ConnectionChanged);
        }
        Ok(session
            .source
            .stream_headers(target)?
            .into_iter()
            .map(|(name, value)| RequestHeader { name, value })
            .collect())
    }
}

fn check_owner(media: &crate::media::Media, owner: &Arc<MediaProfile>) -> Result<(), MediaError> {
    if media.downloads.is_offline_mode()
        || owner.profile.cancellation().is_cancelled()
        || media
            .current_profile()
            .is_none_or(|current| !Arc::ptr_eq(&current, owner))
    {
        return Err(MediaError::ConnectionChanged);
    }
    Ok(())
}

fn safe_url(endpoint: &Url, url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.origin() == endpoint.origin()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

fn eligible(parent: &ServerItemId, endpoint: &Url, rows: Vec<LocalTrailer>) -> Vec<LocalTrailer> {
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    rows.into_iter()
        .filter(|row| {
            let path = row.part.stream.path();
            row.item != *parent
                && !row.item.as_str().trim().is_empty()
                && safe_url(endpoint, &row.part.stream)
                && row
                    .part
                    .stream
                    .query_pairs()
                    .all(|(key, value)| match key.as_ref() {
                        "Static" => value == "true",
                        "MediaSourceId" => {
                            !value.is_empty()
                                && value.len() <= 128
                                && value
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                        }
                        _ => false,
                    })
                && !path.trim_matches('/').is_empty()
                && !ids.contains(&row.item)
                && paths.insert(path.to_owned())
                && ids.insert(row.item.clone())
        })
        .take(MAX_TRAILERS)
        .collect()
}

impl App {
    pub async fn title_trailers(&self, card: &Card) -> Result<Vec<Trailer>, MediaError> {
        if self.synthetic_catalog || self.is_offline_mode() || card.kind == crate::TitleKind::Manga
        {
            return Ok(Vec::new());
        }
        let mut keys = Vec::new();
        if matches!(card.key, TitleKey::Server { .. }) {
            keys.push(card.key.clone());
        }
        let mut servers = HashSet::new();
        for source in &card.playable_sources {
            if let Availability::ServerItem { server, item, .. } = source {
                if !servers.insert(server)
                    || matches!(&card.key, TitleKey::Server {server: own, ..} if server == own)
                {
                    continue;
                }
                let key = TitleKey::Server {
                    server: server.clone(),
                    item: item.clone(),
                };
                // Unified cards carry episode IDs. Ask for the parent once per server.
                let key = self
                    .cached_spotlight_title(&key)
                    .map_or(key, |(parent, _)| parent.key);
                if !keys.contains(&key) {
                    keys.push(key);
                }
                if keys.len() >= 3 {
                    break;
                }
            }
        }
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let (media, owner) = self.media_profile()?;
        let mut failure = None;
        for key in keys {
            let trailers = match Self::trailers_for(&media, &owner, &key).await {
                Ok(rows) => rows,
                Err(MediaError::ServerUnavailable(_)) => continue,
                Err(MediaError::Server(error)) => {
                    failure = Some(MediaError::Server(error));
                    continue;
                }
                Err(error) => return Err(error),
            };
            if !trailers.is_empty() {
                return Ok(trailers);
            }
        }
        failure.map_or_else(|| Ok(Vec::new()), Err)
    }

    pub async fn trailers(&self, key: &TitleKey) -> Result<Vec<Trailer>, MediaError> {
        if self.synthetic_catalog
            || self.is_offline_mode()
            || !matches!(key, TitleKey::Server { .. })
        {
            return Ok(Vec::new());
        }
        let (media, profile) = self.media_profile()?;
        Self::trailers_for(&media, &profile, key).await
    }

    async fn trailers_for(
        media: &Arc<crate::media::Media>,
        owner: &Arc<MediaProfile>,
        key: &TitleKey,
    ) -> Result<Vec<Trailer>, MediaError> {
        check_owner(media, owner)?;
        let (session, parent) = owner.target(key)?;
        let Some(provider) = session.source.playback_init() else {
            return Ok(Vec::new());
        };
        let endpoint = session.endpoint().ok_or(MediaError::ConnectionChanged)?;
        // Poll inline, not via a detached worker: navigation away drops
        // the request, and a slow first server cannot starve the next.
        let cancelled = owner.profile.cancellation();
        let rows = tokio::select! {
            biased;
            ()=cancelled.cancelled()=>return Err(MediaError::ConnectionChanged),
            outcome=tokio::time::timeout(Duration::from_secs(5),provider.local_trailers(&parent))=>match outcome{
                Ok(rows)=>rows?,
                Err(_)=>return Ok(Vec::new()),
            },
        };
        check_owner(media, owner)?;
        owner.ensure_current(&session)?;
        if session.endpoint().as_ref() != Some(&endpoint) {
            return Err(MediaError::ConnectionChanged);
        }
        Ok(eligible(&parent, &endpoint, rows)
            .into_iter()
            .filter(|row| session.source.stream_headers(&row.part.stream).is_ok())
            .map(|row| Trailer {
                key: TitleKey::Server {
                    server: session.id.clone(),
                    item: row.item,
                },
                title: LocalTrailer::display_title(Some(&row.title)),
                duration: row.part.duration.filter(|d| !d.is_zero()),
                source: Arc::new(Source {
                    media: Arc::downgrade(media),
                    owner: Arc::downgrade(owner),
                    session: Arc::downgrade(&session),
                    endpoint: endpoint.clone(),
                    stream: row.part.stream,
                }),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn retained_trailer_owner_is_rejected_after_profile_switch() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::start(
            crate::StartConfig {
                database_path: dir.path().join("trailer.redb"),
                synthetic_catalog: false,
            },
            Arc::new(crate::MemorySecretStore::default()),
        )
        .await
        .unwrap();
        let (media, owner) = app.media_profile().unwrap();
        check_owner(&media, &owner).unwrap();
        app.set_offline_mode(true).unwrap();
        assert!(app.connected_history().await.unwrap().is_empty());
        assert!(matches!(
            check_owner(&media, &owner),
            Err(MediaError::ConnectionChanged)
        ));
        app.set_offline_mode(false).unwrap();
        let guest = app.create_profile("Guest".into(), None).await.unwrap();
        app.switch_profile(guest.id, None).await.unwrap();
        assert!(matches!(
            check_owner(&media, &owner),
            Err(MediaError::ConnectionChanged)
        ));
        app.shutdown().await;
    }

    #[test]
    fn trailers_drop_parent_duplicates_and_foreign_streams() {
        let endpoint = Url::parse("https://server.example/").unwrap();
        let make = |id: &str, path: &str| LocalTrailer {
            item: ServerItemId::new(id),
            title: "Trailer".into(),
            part: akaru_servers::MediaPart {
                stream: endpoint.join(path).unwrap(),
                duration: None,
                offset: Duration::ZERO,
            },
        };
        let rows = vec![
            make("parent", "film"),
            make("1", "//elsewhere.example/foo"),
            make("1", "//a:b@server.example/foo"),
            make("foreign-query", "c?api_key=ignored"),
            make("1", "a?Static=true&MediaSourceId=abc_1"),
            make("1", "b"),
            make("2", "a?token=redacted"),
            make("2", "b"),
        ];
        let filtered = eligible(&ServerItemId::new("parent"), &endpoint, rows);
        assert_eq!(
            filtered.iter().map(|r| r.item.as_str()).collect::<Vec<_>>(),
            ["1", "2"]
        );
    }
}
