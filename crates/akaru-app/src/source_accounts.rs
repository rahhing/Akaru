use akaru_types::DebridProvider;

use crate::{
    App, MediaError, ProfileId, ReadingError,
    seerr::SeerrAppError,
    streaming::{StreamingError, TorrentClient, clients::client_secret},
};

#[derive(Debug, thiserror::Error)]
pub enum SourceAccountsError {
    #[error("the debrid and torrent accounts could not be forgotten")]
    Streaming(#[from] StreamingError),
    #[error("the request server could not be forgotten")]
    Requests(#[from] SeerrAppError),
    #[error("the book catalogs could not be forgotten")]
    Catalogs(#[from] ReadingError),
    #[error("the media servers could not be forgotten")]
    Media(#[from] MediaError),
}

impl App {
    pub(crate) async fn forget_source_accounts(
        &self,
        profile: &ProfileId,
    ) -> Result<(), SourceAccountsError> {
        for &provider in DebridProvider::ALL {
            self.disconnect_debrid(provider).await?;
        }

        for client in [TorrentClient::QBittorrent, TorrentClient::Transmission] {
            self.streaming
                .secrets
                .delete(&client_secret(profile, client)?)
                .map_err(StreamingError::from)?;
        }

        self.seerr_disconnect(profile.clone()).await?;
        self.forget_opds_catalogs(profile)?;

        if let Some(media) = &self.media {
            media.forget_profile(profile)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_types::DebridProvider;
    use url::Url;
    use uuid::Uuid;

    use crate::{
        App, MemorySecretStore, OpdsCatalog, SecretId, SecretStore, SecretValue, StartConfig,
        streaming::{TorrentClient, clients::client_secret, debrid_secret},
    };

    #[tokio::test]
    async fn a_deleted_profile_takes_its_source_accounts_with_it_and_no_other() {
        let folder = tempfile::tempdir().unwrap();
        let secrets = Arc::new(MemorySecretStore::default());
        let config = StartConfig {
            database_path: folder.path().join("akaru.redb"),
            synthetic_catalog: false,
        };

        let app = App::start(config, secrets.clone()).await.unwrap();
        let staying = app.active_profile().unwrap().id;
        let leaving = app.create_profile("Guest".into(), None).await.unwrap().id;

        app.switch_profile(leaving.clone(), None).await.unwrap();

        let catalog = Uuid::new_v4();
        let accounts = |profile: &crate::ProfileId| {
            DebridProvider::ALL
                .iter()
                .map(|&provider| debrid_secret(profile, provider).unwrap())
                .chain(
                    [TorrentClient::QBittorrent, TorrentClient::Transmission]
                        .map(|client| client_secret(profile, client).unwrap()),
                )
                .chain([
                    SecretId::new(format!("seerr/{profile}")).unwrap(),
                    SecretId::new(format!("opds/{profile}/{catalog}")).unwrap(),
                ])
                .collect::<Vec<_>>()
        };

        app.write_opds_catalogs(
            &leaving,
            vec![OpdsCatalog {
                id: catalog,
                name: "Shelf".into(),
                url: Url::parse("https://books.example/opds").unwrap(),
                authenticated: true,
            }],
        )
        .unwrap();

        for id in accounts(&leaving).iter().chain(&accounts(&staying)) {
            secrets
                .set(id, &SecretValue::new(b"kept".to_vec()))
                .unwrap();
        }

        assert_eq!(app.delete_profile().await.unwrap(), leaving);

        for id in accounts(&leaving) {
            assert!(secrets.get(&id).unwrap().is_none(), "{id:?} stayed behind");
        }
        for id in accounts(&staying) {
            assert!(
                secrets.get(&id).unwrap().is_some(),
                "{id:?} belongs to another"
            );
        }
    }
}
