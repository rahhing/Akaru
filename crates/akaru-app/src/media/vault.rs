use std::sync::Arc;

use akaru_servers::{ClientIdentity, Endpoint, Source, Token};
use akaru_store::{Record, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::model::{ConnectionStatus, MediaError, ServerSummary};
use crate::{ProfileId, SecretId, SecretStore, SecretValue, ServerBackend, ServerId};

const INSTALLATIONS: TableSpec<&str, Installation> = TableSpec::new("server_installation");
const CONNECTIONS: TableSpec<&str, SavedServer> = TableSpec::new("server_profiles");

#[derive(Deserialize, Serialize)]
struct Installation(String);

impl Record for Installation {}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct SavedEndpoint {
    pub(super) url: String,
    pub(super) allow_lan_http: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct SavedServer {
    pub(super) id: ServerId,
    pub(super) backend: ServerBackend,
    name: String,
    pub(super) version: Option<String>,
    pub(super) user: Option<String>,
    pub(super) endpoints: Vec<SavedEndpoint>,
    pub(super) secret: String,
}

impl Record for SavedServer {}

impl SavedServer {
    pub(super) fn summary(&self, status: ConnectionStatus) -> ServerSummary {
        ServerSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            backend: self.backend,
            version: self.version.clone(),
            status,
        }
    }
}

pub(super) struct Vault {
    pub(super) store: Arc<Store>,
    pub(super) secrets: Arc<dyn SecretStore>,
}

impl Vault {
    pub(super) fn identity(&self) -> Result<ClientIdentity, MediaError> {
        let write = self.store.write()?;
        let mut table = write.open(&INSTALLATIONS)?;

        if let Some(record) = table.get("client")? {
            return Ok(ClientIdentity::parse(&record.0)?);
        }

        let identity = ClientIdentity::generate();

        table.insert("client", &Installation(identity.installation_id()))?;
        drop(table);
        write.commit()?;

        Ok(identity)
    }

    pub(super) fn connections(&self, profile: &ProfileId) -> Result<Vec<SavedServer>, StoreError> {
        let write = self.store.write()?;

        drop(write.open(&CONNECTIONS)?);
        write.commit()?;

        let prefix = format!("{profile}/");
        let read = self.store.read()?;
        let table = read.open(&CONNECTIONS)?;
        let mut records = Vec::new();

        for row in table.range(prefix.as_str()..)? {
            let (key, saved) = row?;

            if !key.value().starts_with(&prefix) {
                break;
            }

            records.push(saved);
        }

        Ok(records)
    }

    pub(super) fn forget(&self, profile: &ProfileId) -> Result<(), MediaError> {
        let prefix = format!("{profile}/");
        let write = self.store.write()?;

        let secrets = {
            let mut table = write.open(&CONNECTIONS)?;
            let mut rows = Vec::new();

            for row in table.range(prefix.as_str()..)? {
                let (key, saved) = row?;
                let key = key.value();

                if !key.starts_with(&prefix) {
                    break;
                }

                rows.push((key.to_owned(), saved.secret));
            }

            for (key, _) in &rows {
                table.remove(key.as_str())?;
            }

            rows.into_iter()
                .map(|(_, secret)| secret)
                .collect::<Vec<_>>()
        };

        write.commit()?;

        for secret in secrets {
            self.secrets.delete(&SecretId::new(secret)?)?;
        }

        Ok(())
    }

    pub(super) fn token(&self, row: &SavedServer) -> Result<Token, MediaError> {
        let id = SecretId::new(row.secret.clone())?;
        let value = self
            .secrets
            .get(&id)?
            .ok_or_else(|| MediaError::MissingCredential(row.id.clone()))?;
        let token = std::str::from_utf8(value.expose())
            .ok()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| MediaError::InvalidCredential(row.id.clone()))?;

        Ok(Token::new(token))
    }

    pub(super) fn save(
        &self,
        profile: &ProfileId,
        row: &SavedServer,
        token: Token,
    ) -> Result<SecretId, MediaError> {
        let reference = SecretId::new(row.secret.clone())?;
        let value = SecretValue::new(token.reveal().as_bytes().to_vec());

        self.secrets.set(&reference, &value)?;

        match self.save_record(profile, row) {
            Ok(previous) => {
                if let Some(previous) = previous
                    && let Ok(id) = SecretId::new(previous.secret)
                {
                    let _ = self.secrets.delete(&id);
                }

                Ok(reference)
            }
            Err(error) => {
                let _ = self.secrets.delete(&reference);

                Err(error.into())
            }
        }
    }

    fn save_record(
        &self,
        profile: &ProfileId,
        row: &SavedServer,
    ) -> Result<Option<SavedServer>, StoreError> {
        let key = format!("{profile}/{}", row.id);
        let write = self.store.write()?;
        let mut table = write.open(&CONNECTIONS)?;

        let previous = table.get(key.as_str())?;

        table.insert(key.as_str(), row)?;
        drop(table);
        write.commit()?;

        Ok(previous)
    }
}

pub(super) fn saved_server(
    id: ServerId,
    name: String,
    source: &dyn Source,
    user: Option<String>,
    candidates: Vec<Endpoint>,
) -> SavedServer {
    let endpoints = candidates
        .into_iter()
        .map(|endpoint| {
            let mut url = endpoint.url().clone();

            url.set_query(None);
            url.set_fragment(None);

            let allow_lan_http = url.scheme() == "http" && endpoint.authorize().is_ok();

            SavedEndpoint {
                url: url.into(),
                allow_lan_http,
            }
        })
        .collect();
    let profile = source.profile();

    SavedServer {
        id,
        name,
        backend: profile.backend,
        version: profile.version.clone(),
        user,
        endpoints,
        secret: format!("media-server/{}", Uuid::new_v4()),
    }
}

#[cfg(test)]
mod forget_tests {
    use std::sync::Arc;

    use akaru_secrets::MemorySecretStore;
    use akaru_servers::Token;
    use akaru_store::Store;

    use super::{SavedServer, Vault};
    use crate::{ProfileId, SecretId, SecretStore, ServerBackend, ServerId};

    fn saved(id: &str) -> SavedServer {
        SavedServer {
            id: ServerId::new(id),
            backend: ServerBackend::Jellyfin,
            name: id.to_owned(),
            version: None,
            user: None,
            endpoints: Vec::new(),
            secret: format!("media-server/{id}"),
        }
    }

    #[test]
    fn forgetting_a_profile_drops_only_its_servers_and_tokens() {
        let secrets = Arc::new(MemorySecretStore::default());
        let vault = Vault {
            store: Arc::new(Store::in_memory().unwrap()),
            secrets: secrets.clone(),
        };
        let leaving = ProfileId::new("leaving");
        let staying = ProfileId::new("staying");

        vault
            .save(&leaving, &saved("den"), Token::new("a"))
            .unwrap();
        vault
            .save(&leaving, &saved("loft"), Token::new("b"))
            .unwrap();
        vault
            .save(&staying, &saved("attic"), Token::new("c"))
            .unwrap();

        vault.forget(&leaving).unwrap();

        let secret = |id: &str| {
            secrets
                .get(&SecretId::new(format!("media-server/{id}")).unwrap())
                .unwrap()
        };

        assert!(vault.connections(&leaving).unwrap().is_empty());
        assert_eq!(vault.connections(&staying).unwrap().len(), 1);
        assert!(secret("den").is_none() && secret("loft").is_none());
        assert!(secret("attic").is_some());
    }
}
