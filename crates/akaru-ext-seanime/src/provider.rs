use std::{collections::BTreeMap, num::NonZeroUsize, sync::Arc, time::Duration};

use akaru_ext_runtime::{
    CallFailure, CallTrace, HostServices, IsolatePool, IsolateSpec, Limits, RuntimeError, Script,
    SharedStore,
};
use akaru_net::{ClientProfile, FetchError, ScopedClient};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    lenient::canonicalize_keys,
    manifest::{ExtensionKind, SeanimeManifest},
    ops::{AssetStore, provider_ops},
    source::{SourceError, prepare_source},
    types::{
        AnimeProviderSettings, AnimeSearchOptions, AnimeSmartSearchOptions, AnimeTorrent,
        CANONICAL_KEYS, CatalogSettings, ChapterDetails, ChapterPage, EpisodeDetails,
        EpisodeServer, MangaSearchOptions, MangaSearchResult, MangaSettings, NovelChapter,
        NovelChapterContent, NovelDetails, NovelSearchOptions, NovelSearchResult,
        OnlinestreamSearchOptions, OnlinestreamSearchResult, OnlinestreamSettings,
        ProviderSettings,
    },
};

pub const SEANIME_COMPAT_VERSION: &str = "3.10.5";
pub const SEANIME_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

const PRELUDE_NAME: &str = "seanime.js";
const PRELUDE: &str = include_str!("prelude/seanime.js");
const BINDING_NAME: &str = "seanime-bind.js";
const PROVIDER_BINDING: &str = "Object.defineProperty(globalThis, \"__akaruProvider\", { value: typeof Provider === \"undefined\" ? undefined : Provider, writable: true, configurable: true, enumerable: false });";
const CALL_ENTRY: &str = "__akaruCall";
const PROBE_ENTRY: &str = "__akaruProbe";
const PROVIDER_CALL_DEADLINE: Duration = Duration::from_secs(60);
const PROVIDER_POOL_SIZE: NonZeroUsize = NonZeroUsize::new(2).unwrap();

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{} extensions are not providers", kind.as_str())]
    NotAProvider { kind: ExtensionKind },
    #[error("extension source could not be prepared")]
    Source(#[from] SourceError),
    #[error("network client could not be created")]
    Network(#[source] FetchError),
    #[error("extension could not be started")]
    Runtime(#[source] RuntimeError),
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("{} does not implement {method}", kind.as_str())]
    WrongKind {
        kind: ExtensionKind,
        method: &'static str,
    },
    #[error("arguments for {method} could not be encoded")]
    Arguments {
        method: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("extension runtime failed during {method}")]
    Runtime {
        method: &'static str,
        #[source]
        source: RuntimeError,
    },
    #[error("{method} failed: {failure}")]
    Call {
        method: &'static str,
        failure: CallFailure,
        trace: CallTrace,
    },
    #[error("{method} returned nothing")]
    NoResult { method: &'static str },
    #[error("{method} returned a value of the wrong shape")]
    InvalidResult {
        method: &'static str,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProbe {
    pub provider_defined: bool,
    pub methods: Vec<String>,
    pub constructor_error: Option<String>,
}

impl ProviderProbe {
    pub fn has_method(&self, method: &str) -> bool {
        self.methods.iter().any(|name| name == method)
    }

    pub fn missing_methods(&self, kind: ExtensionKind) -> Vec<&'static str> {
        kind.required_methods()
            .iter()
            .filter(|method| !self.has_method(method))
            .copied()
            .collect()
    }

    pub fn missing_essential_methods(&self, kind: ExtensionKind) -> Vec<&'static str> {
        kind.essential_methods()
            .iter()
            .filter(|method| !self.has_method(method))
            .copied()
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct SeanimeProviderSpec {
    pub manifest: SeanimeManifest,
    pub payload: String,
    pub saved_preferences: Vec<(String, String)>,
    pub network: ClientProfile,
    pub limits: Limits,
    pub pool_size: NonZeroUsize,
    pub store: SharedStore,
    pub assets: Option<Arc<dyn AssetStore>>,
}

impl SeanimeProviderSpec {
    pub fn new(manifest: SeanimeManifest, payload: String) -> Self {
        Self {
            manifest,
            payload,
            saved_preferences: Vec::new(),
            network: seanime_network_profile(),
            limits: Limits {
                call_deadline: PROVIDER_CALL_DEADLINE,
                ..Limits::default()
            },
            pool_size: PROVIDER_POOL_SIZE,
            store: SharedStore::default(),
            assets: None,
        }
    }

    fn effective_preferences(&self) -> BTreeMap<String, String> {
        let mut preferences: BTreeMap<String, String> =
            self.manifest.default_preferences().into_iter().collect();

        preferences.extend(self.saved_preferences.iter().cloned());
        preferences
    }
}

pub fn seanime_network_profile() -> ClientProfile {
    ClientProfile {
        default_user_agent: SEANIME_USER_AGENT.to_owned(),
        ..ClientProfile::default()
    }
}

#[derive(Clone, Debug)]
pub struct SeanimeProvider {
    id: String,
    kind: ExtensionKind,
    pool: IsolatePool,
}

impl SeanimeProvider {
    pub async fn load(
        spec: SeanimeProviderSpec,
        runtime: tokio::runtime::Handle,
    ) -> Result<Self, LoadError> {
        let kind = spec.manifest.kind;

        if !kind.is_provider() {
            return Err(LoadError::NotAProvider { kind });
        }

        let preferences = spec.effective_preferences();
        let preference_pairs: Vec<(String, String)> = preferences
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let source = prepare_source(&spec.manifest, &spec.payload, &preference_pairs)?;

        let http = ScopedClient::new(spec.network.clone()).map_err(LoadError::Network)?;
        let services = HostServices {
            http,
            store: spec.store.clone(),
            preferences: Arc::new(preferences),
            json_ops: provider_ops(spec.assets),
            runtime,
        };
        let isolate = IsolateSpec {
            extension_id: spec.manifest.id.clone(),
            scripts: vec![
                Script {
                    name: PRELUDE_NAME.to_owned(),
                    source: PRELUDE.to_owned(),
                },
                Script {
                    name: format!("{}.js", spec.manifest.id),
                    source,
                },
                Script {
                    name: BINDING_NAME.to_owned(),
                    source: PROVIDER_BINDING.to_owned(),
                },
            ],
            limits: spec.limits.clone(),
            pool_size: spec.pool_size,
        };

        let pool = IsolatePool::start(isolate, services)
            .await
            .map_err(LoadError::Runtime)?;
        Ok(Self {
            id: spec.manifest.id,
            kind,
            pool,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn kind(&self) -> ExtensionKind {
        self.kind
    }

    pub async fn probe(&self) -> Result<ProviderProbe, ProviderError> {
        let output = self
            .pool
            .call(PROBE_ENTRY, Vec::new())
            .await
            .map_err(|source| ProviderError::Runtime {
                method: "probe",
                source,
            })?;
        let value = output.result.map_err(|failure| ProviderError::Call {
            method: "probe",
            failure,
            trace: output.trace,
        })?;
        serde_json::from_value(value).map_err(|source| ProviderError::InvalidResult {
            method: "probe",
            source,
        })
    }

    pub async fn call_raw(
        &self,
        method: &'static str,
        args: Vec<Value>,
    ) -> Result<(Value, CallTrace), ProviderError> {
        let mut call_args = Vec::with_capacity(args.len() + 1);

        call_args.push(Value::String(method.to_owned()));
        call_args.extend(args);

        let output = self
            .pool
            .call(CALL_ENTRY, call_args)
            .await
            .map_err(|source| ProviderError::Runtime { method, source })?;
        match output.result {
            Ok(value) => Ok((value, output.trace)),
            Err(failure) => Err(ProviderError::Call {
                method,
                failure,
                trace: output.trace,
            }),
        }
    }

    pub async fn call_decoded<T: DeserializeOwned>(
        &self,
        method: &'static str,
        args: Vec<Value>,
    ) -> Result<(T, CallTrace), ProviderError> {
        let (value, trace) = self.call_raw(method, args).await?;
        Ok((decode(method, value)?, trace))
    }

    async fn call_typed<T: DeserializeOwned>(
        &self,
        method: &'static str,
        args: Vec<Value>,
    ) -> Result<T, ProviderError> {
        let (value, _trace) = self.call_decoded(method, args).await?;
        Ok(value)
    }

    fn require(&self, kind: ExtensionKind, method: &'static str) -> Result<(), ProviderError> {
        if self.kind == kind {
            Ok(())
        } else {
            Err(ProviderError::WrongKind {
                kind: self.kind,
                method,
            })
        }
    }

    fn tag<T>(&self, items: &mut [T], provider: impl Fn(&mut T) -> &mut String) {
        for item in items {
            *provider(item) = self.id.clone();
        }
    }

    pub async fn settings(&self) -> Result<ProviderSettings, ProviderError> {
        const METHOD: &str = "getSettings";
        Ok(match self.kind {
            ExtensionKind::AnimeTorrentProvider => ProviderSettings::AnimeTorrentProvider(
                self.call_typed::<AnimeProviderSettings>(METHOD, Vec::new())
                    .await?,
            ),
            ExtensionKind::OnlinestreamProvider => ProviderSettings::OnlinestreamProvider(
                self.call_typed::<OnlinestreamSettings>(METHOD, Vec::new())
                    .await?,
            ),
            ExtensionKind::MangaProvider => ProviderSettings::MangaProvider(
                self.call_typed::<MangaSettings>(METHOD, Vec::new()).await?,
            ),
            ExtensionKind::CustomSource => ProviderSettings::CatalogSource(
                self.call_typed::<CatalogSettings>(METHOD, Vec::new())
                    .await?,
            ),
            kind @ (ExtensionKind::NovelProvider
            | ExtensionKind::Plugin
            | ExtensionKind::Unknown) => {
                return Err(ProviderError::WrongKind {
                    kind,
                    method: METHOD,
                });
            }
        })
    }

    pub async fn search_torrents(
        &self,
        options: &AnimeSearchOptions,
    ) -> Result<Vec<AnimeTorrent>, ProviderError> {
        const METHOD: &str = "search";

        self.require(ExtensionKind::AnimeTorrentProvider, METHOD)?;

        let mut torrents: Vec<AnimeTorrent> = self
            .call_typed(METHOD, vec![encode(METHOD, options)?])
            .await?;

        self.tag(&mut torrents, |torrent| &mut torrent.provider);
        Ok(torrents)
    }

    pub async fn smart_search_torrents(
        &self,
        options: &AnimeSmartSearchOptions,
    ) -> Result<Vec<AnimeTorrent>, ProviderError> {
        const METHOD: &str = "smartSearch";

        self.require(ExtensionKind::AnimeTorrentProvider, METHOD)?;

        let mut torrents: Vec<AnimeTorrent> = self
            .call_typed(METHOD, vec![encode(METHOD, options)?])
            .await?;

        self.tag(&mut torrents, |torrent| &mut torrent.provider);
        Ok(torrents)
    }

    pub async fn latest_torrents(&self) -> Result<Vec<AnimeTorrent>, ProviderError> {
        const METHOD: &str = "getLatest";

        self.require(ExtensionKind::AnimeTorrentProvider, METHOD)?;

        let mut torrents: Vec<AnimeTorrent> = self.call_typed(METHOD, Vec::new()).await?;

        self.tag(&mut torrents, |torrent| &mut torrent.provider);
        Ok(torrents)
    }

    pub async fn torrent_info_hash(&self, torrent: &AnimeTorrent) -> Result<String, ProviderError> {
        const METHOD: &str = "getTorrentInfoHash";

        self.require(ExtensionKind::AnimeTorrentProvider, METHOD)?;
        self.call_typed(METHOD, vec![encode(METHOD, torrent)?])
            .await
    }

    pub async fn torrent_magnet_link(
        &self,
        torrent: &AnimeTorrent,
    ) -> Result<String, ProviderError> {
        const METHOD: &str = "getTorrentMagnetLink";

        self.require(ExtensionKind::AnimeTorrentProvider, METHOD)?;
        self.call_typed(METHOD, vec![encode(METHOD, torrent)?])
            .await
    }

    pub async fn search_streams(
        &self,
        options: &OnlinestreamSearchOptions,
    ) -> Result<Vec<OnlinestreamSearchResult>, ProviderError> {
        const METHOD: &str = "search";

        self.require(ExtensionKind::OnlinestreamProvider, METHOD)?;
        self.call_typed(METHOD, vec![encode(METHOD, options)?])
            .await
    }

    pub async fn find_episodes(&self, id: &str) -> Result<Vec<EpisodeDetails>, ProviderError> {
        const METHOD: &str = "findEpisodes";

        self.require(ExtensionKind::OnlinestreamProvider, METHOD)?;

        let mut episodes: Vec<EpisodeDetails> = self
            .call_typed(METHOD, vec![Value::String(id.to_owned())])
            .await?;

        self.tag(&mut episodes, |episode| &mut episode.provider);
        Ok(episodes)
    }

    pub async fn find_episode_server(
        &self,
        episode: &EpisodeDetails,
        server: &str,
    ) -> Result<EpisodeServer, ProviderError> {
        const METHOD: &str = "findEpisodeServer";

        self.require(ExtensionKind::OnlinestreamProvider, METHOD)?;

        let args = vec![encode(METHOD, episode)?, Value::String(server.to_owned())];
        let mut found: EpisodeServer = self.call_typed(METHOD, args).await?;

        found.provider = self.id.clone();
        Ok(found)
    }

    pub async fn search_manga(
        &self,
        options: &MangaSearchOptions,
    ) -> Result<Vec<MangaSearchResult>, ProviderError> {
        const METHOD: &str = "search";

        self.require(ExtensionKind::MangaProvider, METHOD)?;

        let mut results: Vec<MangaSearchResult> = self
            .call_typed(METHOD, vec![encode(METHOD, options)?])
            .await?;

        self.tag(&mut results, |result| &mut result.provider);
        Ok(results)
    }

    pub async fn find_chapters(&self, id: &str) -> Result<Vec<ChapterDetails>, ProviderError> {
        const METHOD: &str = "findChapters";

        self.require(ExtensionKind::MangaProvider, METHOD)?;

        let mut chapters: Vec<ChapterDetails> = self
            .call_typed(METHOD, vec![Value::String(id.to_owned())])
            .await?;

        self.tag(&mut chapters, |chapter| &mut chapter.provider);
        Ok(chapters)
    }

    pub async fn find_chapter_pages(&self, id: &str) -> Result<Vec<ChapterPage>, ProviderError> {
        const METHOD: &str = "findChapterPages";

        self.require(ExtensionKind::MangaProvider, METHOD)?;

        let mut pages: Vec<ChapterPage> = self
            .call_typed(METHOD, vec![Value::String(id.to_owned())])
            .await?;

        self.tag(&mut pages, |page| &mut page.provider);
        Ok(pages)
    }

    pub async fn list_novels(&self) -> Result<Vec<NovelSearchResult>, ProviderError> {
        const METHOD: &str = "listNovels";

        self.require(ExtensionKind::NovelProvider, METHOD)?;
        self.call_typed(METHOD, Vec::new()).await
    }

    pub async fn search_novels(
        &self,
        options: &NovelSearchOptions,
    ) -> Result<Vec<NovelSearchResult>, ProviderError> {
        const METHOD: &str = "search";

        self.require(ExtensionKind::NovelProvider, METHOD)?;
        self.call_typed(METHOD, vec![encode(METHOD, options)?])
            .await
    }

    pub async fn find_novel(&self, id: &str) -> Result<NovelDetails, ProviderError> {
        const METHOD: &str = "findNovel";

        self.require(ExtensionKind::NovelProvider, METHOD)?;
        self.call_typed(METHOD, vec![Value::String(id.to_owned())])
            .await
    }

    pub async fn find_novel_chapters(&self, id: &str) -> Result<Vec<NovelChapter>, ProviderError> {
        const METHOD: &str = "findChapters";

        self.require(ExtensionKind::NovelProvider, METHOD)?;
        self.call_typed(METHOD, vec![Value::String(id.to_owned())])
            .await
    }

    pub async fn find_chapter_content(
        &self,
        id: &str,
    ) -> Result<NovelChapterContent, ProviderError> {
        const METHOD: &str = "findChapterContent";

        self.require(ExtensionKind::NovelProvider, METHOD)?;
        self.call_typed(METHOD, vec![Value::String(id.to_owned())])
            .await
    }
}

fn encode<T: Serialize>(method: &'static str, value: &T) -> Result<Value, ProviderError> {
    serde_json::to_value(value).map_err(|source| ProviderError::Arguments { method, source })
}

fn decode<T: DeserializeOwned>(method: &'static str, value: Value) -> Result<T, ProviderError> {
    if value.is_null() {
        return Err(ProviderError::NoResult { method });
    }
    serde_json::from_value(canonicalize_keys(value, &CANONICAL_KEYS))
        .map_err(|source| ProviderError::InvalidResult { method, source })
}
