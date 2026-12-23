use std::{future::Future, pin::Pin, sync::Weak};

use akaru_debrid::{DebridError, FileId, TorrentId};
use akaru_downloads::{CredentialHeaders, DownloadErrorClass, SourceAuth};
use akaru_net::{ClientProfile, ScopedClient};
use akaru_secrets::SecretId;
use akaru_types::{DebridProvider, ProfileId, ServerId};
use url::Url;

use crate::{
    media::Media,
    streaming::{debrid_kind, debrid_secret},
};

pub(crate) struct ServerCredentials {
    media: Weak<Media>,
}

impl ServerCredentials {
    pub(crate) fn new(media: Weak<Media>) -> Self {
        Self { media }
    }
}

impl CredentialHeaders for ServerCredentials {
    fn headers(&self, server: &ServerId, url: &Url) -> Option<Vec<(String, String)>> {
        let profile = self.media.upgrade()?.current_profile()?;
        let session = profile.session(server).ok()?;

        session.source.stream_headers(url).ok()
    }
    fn reading_request(&self, secret: &str) -> Option<(Url, Vec<(String, String)>)> {
        let media = self.media.upgrade()?;
        let id = SecretId::new(secret).ok()?;

        let value = media.secrets().get(&id).ok()??;
        let file: crate::ReadingFile = serde_json::from_slice(value.expose()).ok()?;
        let credentials = match file.auth {
            SourceAuth::Anonymous => Vec::new(),
            SourceAuth::Server(server) => self.headers(&server, &file.url)?,
            SourceAuth::Opds { secret, origin }
                if file.url.origin().ascii_serialization() == origin =>
            {
                self.opds_headers(&secret)?
            }
            _ => return None,
        };

        let headers = file.headers.into_iter().chain(credentials).collect();

        Some((file.url, headers))
    }

    fn remove_reading_request(&self, secret: &str) {
        if let Some(media) = self.media.upgrade()
            && let Ok(id) = SecretId::new(secret)
        {
            let _removed = media.secrets().delete(&id);
        }
    }

    fn opds_headers(&self, secret: &str) -> Option<Vec<(String, String)>> {
        let media = self.media.upgrade()?;
        let id = SecretId::new(secret).ok()?;

        crate::reading::sources::opds_headers(media.secrets().as_ref(), &id).ok()
    }

    fn torrent_magnet(&self, secret: &str) -> Option<String> {
        let id = SecretId::new(secret).ok()?;
        let value = self.media.upgrade()?.secrets().get(&id).ok()??;

        String::from_utf8(value.expose().to_vec()).ok()
    }

    fn debrid_link<'a>(
        &'a self,
        profile: &'a ProfileId,
        provider: DebridProvider,
        torrent: &'a str,
        file: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Url, DownloadErrorClass>> + Send + 'a>> {
        Box::pin(async move {
            let client = ScopedClient::new(ClientProfile::default())
                .map_err(|_| DownloadErrorClass::Transport)?;
            let secret =
                debrid_secret(profile, provider).map_err(|_| DownloadErrorClass::MissingSource)?;
            let kind = debrid_kind(provider);

            let media = self
                .media
                .upgrade()
                .ok_or(DownloadErrorClass::MissingSource)?;
            let backend = akaru_debrid::connect(kind, client, media.secrets().clone(), secret);
            let torrent = TorrentId::new(kind, torrent).map_err(debrid_download_error)?;
            let file = FileId::new(file);

            let link = backend
                .file_link(&torrent, &file)
                .await
                .map_err(debrid_download_error)?;

            Ok(link.url().clone())
        })
    }
}

fn debrid_download_error(error: DebridError) -> DownloadErrorClass {
    match error {
        DebridError::MissingCredential { .. }
        | DebridError::InvalidCredential { .. }
        | DebridError::Authentication { .. } => DownloadErrorClass::Unauthorized,
        DebridError::PermissionDenied { .. } | DebridError::Quota { .. } => {
            DownloadErrorClass::Forbidden
        }
        DebridError::NotFound { .. } | DebridError::FileNotFound { .. } => {
            DownloadErrorClass::NotFound
        }
        DebridError::RateLimited { retry_after, .. } => DownloadErrorClass::RateLimited {
            retry_after_ms: retry_after.and_then(|delay| delay.as_millis().try_into().ok()),
        },
        DebridError::RequestTimeout { .. } => DownloadErrorClass::Timeout,
        DebridError::Rejected { status, .. } => DownloadErrorClass::from_status(status, None),
        _ => DownloadErrorClass::Transport,
    }
}
