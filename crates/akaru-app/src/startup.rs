use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

use akaru_core::{
    AppScope, BridgeStartError, StartError,
    bridge::FirstLaunchImport,
    diagnostics::{self, Diagnostics, LogConfig},
};
use akaru_device::Device;
use akaru_ids::Index;
use akaru_library::Candidate;
use akaru_metadata::{
    AniZipProvider, AnimeListsProvider, AnimeMetadata, AnimeQuery, DEFAULT_TTL,
    EpisodeMetadataProvider, MetadataEndpoints, MetadataError, MetadataPipeline,
    ProviderRequirement, ProviderStage, TmdbProvider,
};
use akaru_net::{AddressPolicy, ClientProfile, FetchError, ScopedClient};
use parking_lot::Mutex;

use crate::{App, SecretStore, StartConfig, local_library::LocalLibrary, media::MediaOptions};

static DIAGNOSTICS: Mutex<Option<Diagnostics>> = Mutex::new(None);

#[derive(Default)]
pub struct StartupOptions {
    pub data_directory: Option<PathBuf>,
    pub logging: Option<LogConfig>,
    pub candidates: Vec<Candidate>,
    pub id_mappings: Option<Arc<Index>>,
    pub online_metadata: bool,
    pub episode_providers: Vec<Box<dyn EpisodeMetadataProvider>>,
    pub tmdb_api_key: Option<String>,
    pub metadata_endpoints: Option<MetadataEndpoints>,
    pub metadata_address_policy: Option<AddressPolicy>,
    pub device: Device,
}

#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error(transparent)]
    Start(#[from] StartError),
    #[error(transparent)]
    Bridge(#[from] BridgeStartError),
    #[error(transparent)]
    Diagnostics(#[from] diagnostics::InitError),
    #[error("could not initialize the episode metadata client")]
    MetadataClient(#[from] FetchError),
    #[error("could not register an episode metadata provider")]
    MetadataProvider(#[from] MetadataError),
    #[error("a data directory is required to initialize diagnostics")]
    DiagnosticsDirectoryRequired,
}

impl App {
    pub async fn start_with(
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        options: StartupOptions,
    ) -> Result<Self, StartupError> {
        Self::start_with_media(config, secrets, options, MediaOptions::default()).await
    }

    pub(crate) async fn start_with_media(
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        options: StartupOptions,
        media: MediaOptions,
    ) -> Result<Self, StartupError> {
        let diagnostics = match &options.logging {
            Some(logging) => {
                let directory = options
                    .data_directory
                    .as_deref()
                    .ok_or(StartupError::DiagnosticsDirectoryRequired)?;
                let mut handle = DIAGNOSTICS.lock();

                if handle.is_none() {
                    *handle = Some(diagnostics::init(directory, logging.clone())?);
                }

                handle.clone()
            }
            None => None,
        };
        let (scope, imported) = match &options.data_directory {
            Some(directory) => {
                AppScope::open_with_bridge(
                    config.database_path.clone(),
                    secrets.clone(),
                    directory.clone(),
                )
                .await?
            }
            None => (
                AppScope::open(config.database_path.clone(), secrets.clone()).await?,
                None,
            ),
        };
        let media = MediaOptions {
            device: options.device,
            ..media
        };
        let mut metadata = MetadataPipeline::new(scope.store(), DEFAULT_TTL);

        let mut server_anime = None;

        if options.online_metadata {
            let profile = ClientProfile {
                address_policy: options
                    .metadata_address_policy
                    .unwrap_or(ClientProfile::default().address_policy),
                ..ClientProfile::default()
            };
            let client = ScopedClient::new(profile)?;
            let endpoints = options.metadata_endpoints.unwrap_or_default();

            server_anime = Some(Arc::new(crate::server_anime::ServerAnime::new(
                AniZipProvider::new(client.clone(), endpoints.ani_zip.clone()),
                scope.store(),
            )));
            metadata.add_provider(
                ProviderStage::Episodes,
                ProviderRequirement::Required,
                AniZipProvider::new(client.clone(), endpoints.ani_zip),
            )?;
            if let Some(tmdb_key) = options
                .tmdb_api_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty())
            {
                let tmdb = TmdbProvider::new(client, endpoints.tmdb, tmdb_key.to_owned());

                metadata.set_tmdb(tmdb);
            }
        }

        if let Some(index) = &options.id_mappings {
            metadata.add_provider(
                ProviderStage::Episodes,
                ProviderRequirement::Required,
                AnimeListsProvider::new(index.clone()),
            )?;
        }

        let metadata_online = options.online_metadata || !options.episode_providers.is_empty();

        for provider in options.episode_providers {
            metadata.add_provider(
                ProviderStage::Episodes,
                ProviderRequirement::Required,
                ConfiguredProvider(provider),
            )?;
        }

        let local = LocalLibrary::new(
            scope.store(),
            metadata,
            options.id_mappings,
            options.candidates,
        );
        let mut app = Self::from_scope(scope, config, secrets, media, local)?;

        *app.tracking.server_anime.write() = server_anime;
        app.metadata_online = metadata_online;

        app.diagnostics = diagnostics;
        app.bridge_import = imported;

        Ok(app)
    }

    pub fn diagnostics(&self) -> Option<&Diagnostics> {
        self.diagnostics.as_ref()
    }

    pub fn bridge_import(&self) -> Option<&FirstLaunchImport> {
        self.bridge_import.as_ref()
    }
}

struct ConfiguredProvider(Box<dyn EpisodeMetadataProvider>);

impl EpisodeMetadataProvider for ConfiguredProvider {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn apply<'a>(
        &'a self,
        query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        self.0.apply(query, metadata)
    }
}
