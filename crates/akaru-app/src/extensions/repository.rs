use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

use akaru_ext_seanime::{
    ConfigFieldKind, ExtensionKind, MarketplaceEntry, SeanimeManifest, analyze, classify,
};
use akaru_market::{
    AKARU_EXTENSION_API, AkaruManifest, ConfigEntry, ConfigKind, ConfigOption, ExtensionTrust,
    MarketIndex, Permissions, RepositoryDocument, SignatureError, akaru_id_for_seanime, sha256_hex,
    valid_payload_pin, verify_payload, verify_signed,
};
use akaru_net::{
    ClientProfile, FetchRequest, FetchResponse, RedirectMode, ScopedClient, is_public_address,
};
use parking_lot::{Mutex, RwLock};
use url::Url;

use super::{
    BUNDLED, ExtensionError, ExtensionPayload, ExtensionRepository, MarketplaceExtension,
    ProfileExtensions, SavedRepository, provider_kind,
};

const BUNDLED_INDEX: &[u8] = include_bytes!("../../../../marketplace/index/v1/index.json");
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Offer {
    pub entry: MarketplaceExtension,
    payload: Payload,
}

#[derive(Clone)]
enum Payload {
    Pinned {
        url: String,
        inline_manifest_id: Option<String>,
        hash: String,
        language: String,
    },
    Seanime {
        manifest: Box<SeanimeManifest>,
        base: Url,
    },
}

#[derive(Clone)]
pub(super) struct RepositoryCatalog {
    pub name: String,
    pub trust: ExtensionTrust,
    etag: Option<String>,
    offers: Vec<Offer>,
}

pub(super) struct Catalogs {
    profile: ClientProfile,
    client: Mutex<Option<ScopedClient>>,
    bundled: OnceLock<RepositoryCatalog>,
    remote: RwLock<BTreeMap<String, Arc<RepositoryCatalog>>>,
}

impl Catalogs {
    pub fn new(profile: ClientProfile) -> Self {
        Self {
            profile: ClientProfile {
                max_body_bytes: MAX_BODY_BYTES,
                ..profile
            },
            client: Mutex::new(None),
            bundled: OnceLock::new(),
            remote: RwLock::default(),
        }
    }

    fn bundled(&self) -> Result<&RepositoryCatalog, ExtensionError> {
        if self.bundled.get().is_none() {
            let index = MarketIndex::parse(BUNDLED_INDEX)?;

            self.bundled
                .get_or_init(|| index_catalog(index, BUNDLED, ExtensionTrust::Bundled, None, None));
        }

        Ok(self.bundled.get().expect("bundled catalog was loaded"))
    }

    pub fn bundled_details(&self) -> Result<ExtensionRepository, ExtensionError> {
        Ok(ExtensionRepository {
            id: BUNDLED.to_owned(),
            name: self.bundled()?.name.clone(),
            url: String::new(),
            trust: ExtensionTrust::Bundled,
        })
    }

    pub fn offers(&self, state: &ProfileExtensions) -> Result<Vec<Offer>, ExtensionError> {
        let bundled = self.bundled()?;
        let cache = self.remote.read();

        Ok(bundled
            .offers
            .iter()
            .chain(
                state
                    .repositories
                    .keys()
                    .filter_map(|id| cache.get(id))
                    .flat_map(|catalog| &catalog.offers),
            )
            .cloned()
            .collect())
    }

    pub fn remember(&self, id: String, catalog: RepositoryCatalog) {
        self.remote.write().insert(id, Arc::new(catalog));
    }

    pub fn forget(&self, id: &str) {
        self.remote.write().remove(id);
    }

    pub fn contains(&self, entry: &MarketplaceExtension) -> bool {
        self.remote
            .read()
            .get(&entry.repository)
            .is_some_and(|catalog| {
                catalog.offers.iter().any(|offer| {
                    offer.entry.available
                        && offer.entry.id == entry.id
                        && offer.entry.version == entry.version
                })
            })
    }

    pub async fn refresh(
        &self,
        repository: &SavedRepository,
        url: &Url,
    ) -> Result<(), ExtensionError> {
        let id = repository.details.id.as_str();
        let before = self.remote.read().get(id).cloned();
        let result = self.download(repository, url, before.as_deref()).await;
        let mut cache = self.remote.write();

        let unchanged = match (cache.get(id), &before) {
            (Some(current), Some(before)) => Arc::ptr_eq(current, before),
            (None, None) => true,
            _ => false,
        };

        if unchanged {
            match &result {
                Ok(catalog) => {
                    cache.insert(id.to_owned(), Arc::new(catalog.clone()));
                }
                Err(_) => {
                    cache.remove(id);
                }
            }
        }

        result.map(|_| ())
    }

    pub async fn download(
        &self,
        repository: &SavedRepository,
        url: &Url,
        previous: Option<&RepositoryCatalog>,
    ) -> Result<RepositoryCatalog, ExtensionError> {
        let mut request = FetchRequest::get(url.as_str());

        if let Some(etag) = previous.and_then(|catalog| catalog.etag.as_ref()) {
            request
                .headers
                .push(("if-none-match".to_owned(), etag.clone()));
        }

        let response = self.fetch(request).await?;

        if response.status == 304
            && let Some(previous) = previous
        {
            return Ok(previous.clone());
        }

        ensure_success(&response)?;

        let base = source_url(&response.url, None).ok_or(ExtensionError::SourceUrl)?;
        let etag = response.header("etag").map(str::to_owned);
        let document = RepositoryDocument::detect(&response.body)?;

        if let RepositoryDocument::MarketplacePointer(pointer) = document {
            if repository.key.is_some() {
                return Err(SignatureError::Untrusted.into());
            }
            let source = pointer_url(&pointer.source)?;
            let client = ScopedClient::public_uncredentialed(self.profile.clone())
                .map_err(ExtensionError::Client)?;
            let (entries, base) = fetch_pointer_list(source, |request| async move {
                client.fetch(request).await.map_err(ExtensionError::Fetch)
            })
            .await?;
            // The pointer's ETag does not cover the upstream list. Refresh must fetch both.
            return Ok(RepositoryCatalog {
                name: pointer.name,
                trust: ExtensionTrust::Unverified,
                etag: None,
                offers: seanime_list_offers(entries, &repository.details.id, &base),
            });
        }
        let id = &repository.details.id;

        if let RepositoryDocument::AkaruIndex(index) = document {
            let key = repository.key.as_ref().ok_or(ExtensionError::MissingKey)?;
            let mut signature = base.clone();
            let path = format!("{}.minisig", base.path());

            signature.set_path(&path);

            let response_signature = self.get(signature.as_str()).await?;
            let signature = std::str::from_utf8(&response_signature.body)
                .map_err(ExtensionError::SignatureEncoding)?;

            verify_signed(&response.body, signature, std::slice::from_ref(key))?;

            return Ok(index_catalog(
                index,
                id,
                ExtensionTrust::TrustedRepository,
                Some(&base),
                etag,
            ));
        }

        if repository.key.is_some() {
            return Err(SignatureError::Untrusted.into());
        }

        let trust = ExtensionTrust::Unverified;
        let mut name = repository.details.name.clone();

        let offers = match document {
            RepositoryDocument::AkaruManifest(manifest) => {
                let offer = akaru_offer(*manifest, id, &base)?;

                name.clone_from(&offer.entry.name);
                vec![offer]
            }
            RepositoryDocument::SeanimeManifest(manifest) => {
                let offer = seanime_offer(*manifest, id, &base, false, false);

                name.clone_from(&offer.entry.name);
                vec![offer]
            }
            RepositoryDocument::SeanimeMarketplace { entries, .. } => {
                seanime_list_offers(entries, id, &base)
            }
            RepositoryDocument::AkaruIndex(_) | RepositoryDocument::MarketplacePointer(_) => {
                unreachable!()
            }
        };

        Ok(RepositoryCatalog {
            name,
            trust,
            etag,
            offers,
        })
    }

    pub async fn payload(
        &self,
        mut offer: Offer,
    ) -> Result<(MarketplaceExtension, ExtensionPayload), ExtensionError> {
        if !offer.entry.available {
            return Err(ExtensionError::Unsupported);
        }

        validate_identity(&offer.entry.id)?;
        akaru_market::ExtensionVersion::parse(&offer.entry.version)?;

        let mut entry = offer.entry;

        let (source, sha256, language) = match &mut offer.payload {
            Payload::Pinned {
                url,
                inline_manifest_id,
                hash,
                language,
            } => {
                if url.is_empty() {
                    return Err(ExtensionError::MissingPayload);
                }

                let response = self.get(url).await?;

                let source = if let Some(id) = inline_manifest_id {
                    // The pin covers the original, untrimmed script, not the JSON wrapper.
                    // Never take permissions, config or a second URL from this response.
                    let manifest = resolve_manifest(
                        &response,
                        id,
                        &entry.version,
                        provider_kind(&entry.kind),
                    )?;
                    if manifest.language.as_str() != language {
                        return Err(ExtensionError::ManifestIdentity);
                    }
                    if manifest.payload.trim().is_empty() {
                        return Err(ExtensionError::MissingPayload);
                    }
                    verify_payload(manifest.payload.as_bytes(), hash)?;
                    manifest.payload
                } else {
                    verify_payload(&response.body, hash)?;
                    String::from_utf8(response.body.to_vec())
                        .map_err(ExtensionError::PayloadEncoding)?
                };

                (source, hash.clone(), language.clone())
            }
            Payload::Seanime { manifest, base } => {
                let needs_payload = manifest.payload.is_empty() && manifest.payload_uri.is_empty();

                if (needs_payload || manifest.user_config.is_none())
                    && !manifest.manifest_uri.is_empty()
                {
                    let url = source_url(&manifest.manifest_uri, Some(base))
                        .ok_or(ExtensionError::SourceUrl)?;

                    if url != *base {
                        let response = self.get(url.as_str()).await?;
                        let mut resolved = resolve_manifest(
                            &response,
                            &manifest.id,
                            &manifest.version,
                            manifest.kind,
                        )?;

                        if resolved.payload.is_empty() && resolved.payload_uri.is_empty() {
                            resolved.payload.clone_from(&manifest.payload);
                            resolved.payload_uri.clone_from(&manifest.payload_uri);
                        } else {
                            *base =
                                source_url(&response.url, None).ok_or(ExtensionError::SourceUrl)?;
                        }

                        if resolved.user_config.is_none() {
                            resolved.user_config = manifest.user_config.take();
                        }

                        *manifest = resolved;
                    }
                }

                let source = if !manifest.payload.is_empty() {
                    std::mem::take(&mut manifest.payload)
                } else if !manifest.payload_uri.is_empty() {
                    let url = source_url(&manifest.payload_uri, Some(base))
                        .ok_or(ExtensionError::SourceUrl)?;
                    let response = self.get(url.as_str()).await?;

                    String::from_utf8(response.body.to_vec())
                        .map_err(ExtensionError::PayloadEncoding)?
                } else {
                    return Err(ExtensionError::MissingPayload);
                };
                let (compatibility, domains) = source_analysis(manifest, &source);
                let sha256 = sha256_hex(source.as_bytes());
                let language = manifest.language.as_str().to_owned();

                entry.available = entry.available && supported_compatibility(&compatibility);
                entry.compatibility = compatibility;
                entry.config = manifest_config(manifest);
                entry.source_link = public_link(&manifest.payload_uri, Some(base));
                entry
                    .permissions
                    .declared
                    .extend(manifest.permissions.clone());
                entry.permissions.declared = sorted_values(entry.permissions.declared);
                entry.permissions.network_domains = domains;

                (source, sha256, language)
            }
        };

        if !entry.available {
            return Err(ExtensionError::Unsupported);
        }

        let kind = provider_kind(&entry.kind).as_str().to_owned();
        let payload = ExtensionPayload {
            source,
            sha256,
            kind,
            language,
        };

        Ok((entry, payload))
    }

    pub async fn icon(&self, url: &str) -> Result<Vec<u8>, ExtensionError> {
        let url = source_url(url, None).ok_or(ExtensionError::SourceUrl)?;
        let response = self.get(url.as_str()).await?;

        Ok(response.body.to_vec())
    }

    async fn get(&self, url: &str) -> Result<FetchResponse, ExtensionError> {
        let response = self.fetch(FetchRequest::get(url)).await?;

        ensure_success(&response)?;

        Ok(response)
    }

    async fn fetch(&self, request: FetchRequest) -> Result<FetchResponse, ExtensionError> {
        let client = self.client()?;

        client.fetch(request).await.map_err(ExtensionError::Fetch)
    }

    fn client(&self) -> Result<ScopedClient, ExtensionError> {
        let mut client = self.client.lock();

        if let Some(client) = client.as_ref() {
            return Ok(client.clone());
        }

        let created = ScopedClient::new(self.profile.clone()).map_err(ExtensionError::Client)?;

        *client = Some(created.clone());

        Ok(created)
    }
}

fn seanime_list_offers(entries: Vec<MarketplaceEntry>, id: &str, base: &Url) -> Vec<Offer> {
    entries
        .into_iter()
        .map(
            |MarketplaceEntry {
                 manifest,
                 community,
             }| {
                seanime_offer(
                    manifest,
                    id,
                    base,
                    community.broken_tag,
                    community.deprecated_tag,
                )
            },
        )
        .collect()
}

fn pointer_url(value: &str) -> Result<Url, ExtensionError> {
    repository_url(value)
        .ok()
        .filter(|url| url.scheme() == "https" && url.query().is_none())
        .filter(|url| match url.host() {
            Some(url::Host::Ipv4(address)) => is_public_address(address.into()),
            Some(url::Host::Ipv6(address)) => is_public_address(address.into()),
            Some(url::Host::Domain(host)) => host.contains('.') && !host.ends_with(".localhost"),
            None => false,
        })
        .ok_or(ExtensionError::PointerUrl)
}

async fn fetch_pointer_list<F>(
    source: Url,
    fetch: impl FnOnce(FetchRequest) -> F,
) -> Result<(Vec<MarketplaceEntry>, Url), ExtensionError>
where
    F: std::future::Future<Output = Result<FetchResponse, ExtensionError>>,
{
    let mut request = FetchRequest::get(source.as_str());
    // Do not allow the upstream to redirect to credentialed or lower-trust endpoints.
    request.redirect = RedirectMode::Error;
    let response = fetch(request).await?;
    ensure_success(&response)?;
    let base = pointer_url(&response.url)?;
    if let RepositoryDocument::SeanimeMarketplace { entries, .. } =
        RepositoryDocument::detect(&response.body)?
    {
        Ok((entries, base))
    } else {
        Err(ExtensionError::PointerTarget)
    }
}

pub(super) fn repository_url(value: &str) -> Result<Url, ExtensionError> {
    source_url(value.trim(), None)
        .filter(|url| url.fragment().is_none())
        .ok_or(ExtensionError::RepositoryUrl)
}

fn source_url(value: &str, base: Option<&Url>) -> Option<Url> {
    if value.trim().is_empty() {
        return None;
    }

    let url = match base {
        Some(base) => base.join(value).ok()?,
        None => Url::parse(value).ok()?,
    };

    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn public_link(value: &str, base: Option<&Url>) -> String {
    source_url(value, base)
        .filter(|url| url.query().is_none() && url.fragment().is_none())
        .map(|url| url.to_string())
        .unwrap_or_default()
}

fn ensure_success(response: &FetchResponse) -> Result<(), ExtensionError> {
    if response.is_success() {
        Ok(())
    } else {
        Err(ExtensionError::Http(response.status))
    }
}

fn validate_identity(id: &str) -> Result<(), ExtensionError> {
    if id.trim().is_empty() || id.len() > 255 || id.chars().any(|ch| ch.is_control()) {
        Err(ExtensionError::ManifestIdentity)
    } else {
        Ok(())
    }
}

fn resolve_manifest(
    response: &FetchResponse,
    expected_id: &str,
    expected_version: &str,
    expected_kind: ExtensionKind,
) -> Result<Box<SeanimeManifest>, ExtensionError> {
    let RepositoryDocument::SeanimeManifest(manifest) = RepositoryDocument::detect(&response.body)?
    else {
        return Err(ExtensionError::ManifestIdentity);
    };

    let version = akaru_market::ExtensionVersion::parse(&manifest.version)?;
    let expected_version = akaru_market::ExtensionVersion::parse(expected_version)?;

    if manifest.id != expected_id || version != expected_version || manifest.kind != expected_kind {
        return Err(ExtensionError::ManifestIdentity);
    }

    Ok(manifest)
}

fn supported_compatibility(compatibility: &str) -> bool {
    !matches!(compatibility, "unsupported" | "requires-browser")
}

fn runnable(kind: &str, language: &str) -> bool {
    provider_kind(kind).is_provider() && matches!(language, "javascript" | "typescript")
}

fn index_catalog(
    index: MarketIndex,
    repository: &str,
    trust: ExtensionTrust,
    base: Option<&Url>,
    etag: Option<String>,
) -> RepositoryCatalog {
    let offers = index
        .entries
        .into_iter()
        .map(|item| {
            let manifest = item.manifest();
            let language = item.upstream.language;
            let public_network = runnable(&item.kind, &language);
            // The translator leaves payloadUri empty for scripts embedded in a
            // Seanime manifest. Resolve those lazily, only on explicit review.
            let inline_manifest_id = (item.upstream.payload_uri.trim().is_empty()
                && item.upstream.ecosystem == "seanime"
                && public_network
                && validate_identity(&item.upstream.id).is_ok()
                && item.upstream.version == item.version)
                .then_some(item.upstream.id);
            let uri = if inline_manifest_id.is_some() {
                &item.upstream.manifest_uri
            } else {
                &item.upstream.payload_uri
            };
            let url = source_url(uri, base)
                .map(|url| url.to_string())
                .unwrap_or_default();
            let broken = item.upstream_status.broken;
            let deprecated = item.upstream_status.deprecated;

            let available = (public_network || item.kind == "palette")
                && supported_compatibility(&item.compat.level)
                && !broken
                && !deprecated
                && valid_payload_pin(&item.upstream.payload_sha256)
                && !url.is_empty();
            let entry = MarketplaceExtension {
                id: item.id,
                repository: repository.to_owned(),
                name: item.name,
                version: item.version,
                kind: item.kind,
                authors: item.authors,
                description: item.description,
                icon: public_link(&item.icon, base),
                homepage: public_link(&item.homepage, base),
                source_link: public_link(&url, None),
                languages: item.languages,
                compatibility: item.compat.level,
                trust,
                permissions: item.permissions,
                public_network,
                config: safe_config(item.config),
                network_reason: manifest.permissions.network.reason,
                broken,
                deprecated,
                available,
            };
            let payload = Payload::Pinned {
                url,
                inline_manifest_id,
                hash: item.upstream.payload_sha256,
                language,
            };

            Offer { entry, payload }
        })
        .collect();

    RepositoryCatalog {
        name: index.name,
        trust,
        etag,
        offers,
    }
}

fn akaru_offer(
    manifest: AkaruManifest,
    repository: &str,
    base: &Url,
) -> Result<Offer, ExtensionError> {
    validate_identity(&manifest.id)?;

    if manifest.api != AKARU_EXTENSION_API {
        return Err(ExtensionError::ManifestApi(manifest.api));
    }

    let language = match manifest.runtime.as_str() {
        "js" => "javascript".to_owned(),
        "ts" => "typescript".to_owned(),
        _ => manifest.runtime,
    };
    let url = source_url(&manifest.entry, Some(base)).ok_or(ExtensionError::SourceUrl)?;
    let public_network = runnable(&manifest.kind, &language);
    let available = (public_network || manifest.kind == "palette")
        && valid_payload_pin(&manifest.integrity.sha256);

    let entry = MarketplaceExtension {
        id: manifest.id,
        repository: repository.to_owned(),
        name: manifest.name,
        version: manifest.version,
        kind: manifest.kind,
        authors: manifest.authors,
        description: manifest.description,
        icon: public_link(&manifest.icon, Some(base)),
        homepage: public_link(&manifest.homepage, Some(base)),
        source_link: public_link(url.as_str(), None),
        languages: manifest.languages,
        compatibility: if available { "native" } else { "unsupported" }.to_owned(),
        trust: ExtensionTrust::Unverified,
        permissions: Permissions {
            network_domains: manifest.permissions.network.domains,
            declared: manifest.permissions.scopes,
        },
        public_network,
        network_reason: manifest.permissions.network.reason,
        config: safe_config(manifest.config),
        broken: false,
        deprecated: false,
        available,
    };
    let payload = Payload::Pinned {
        url: url.to_string(),
        inline_manifest_id: None,
        hash: manifest.integrity.sha256,
        language,
    };

    Ok(Offer { entry, payload })
}

fn seanime_offer(
    manifest: SeanimeManifest,
    repository: &str,
    base: &Url,
    broken: bool,
    deprecated: bool,
) -> Offer {
    let kind = manifest.kind.akaru_kind().to_owned();
    let public_network = runnable(&kind, manifest.language.as_str());
    let (compatibility, network_domains) = if manifest.payload.is_empty() {
        (
            if public_network {
                "review-on-install"
            } else {
                "unsupported"
            }
            .to_owned(),
            Vec::new(),
        )
    } else {
        source_analysis(&manifest, &manifest.payload)
    };

    let available =
        public_network && !broken && !deprecated && supported_compatibility(&compatibility);
    let language = manifest.language_tag();
    let languages = if language.is_empty() {
        Vec::new()
    } else {
        vec![language]
    };

    let entry = MarketplaceExtension {
        id: akaru_id_for_seanime(&manifest.id),
        repository: repository.to_owned(),
        name: if manifest.name.is_empty() {
            manifest.id.clone()
        } else {
            manifest.name.clone()
        },
        version: manifest.version.clone(),
        kind,
        authors: if manifest.author.is_empty() {
            Vec::new()
        } else {
            vec![manifest.author.clone()]
        },
        description: manifest.description.clone(),
        icon: public_link(&manifest.icon, Some(base)),
        homepage: public_link(&manifest.website, Some(base)),
        languages,
        compatibility,
        source_link: public_link(&manifest.payload_uri, Some(base)),
        trust: ExtensionTrust::Unverified,
        public_network,
        network_reason: String::new(),
        permissions: Permissions {
            network_domains,
            declared: sorted_values(manifest.permissions.clone()),
        },
        config: manifest_config(&manifest),
        broken,
        deprecated,
        available,
    };
    let payload = Payload::Seanime {
        manifest: Box::new(manifest),
        base: base.clone(),
    };

    Offer { entry, payload }
}

fn source_analysis(manifest: &SeanimeManifest, source: &str) -> (String, Vec<String>) {
    let analysis = analyze(source, manifest.language);
    let (level, _) = classify(manifest.kind, &analysis);
    let domains = analysis
        .map(|analysis| analysis.domains.into_iter().collect())
        .unwrap_or_default();

    (level.as_str().to_owned(), domains)
}

fn manifest_config(manifest: &SeanimeManifest) -> Vec<ConfigEntry> {
    let fields = manifest
        .user_config
        .iter()
        .flat_map(|config| &config.fields)
        .map(|field| ConfigEntry {
            key: field.name.clone(),
            label: field.label.clone(),
            kind: match field.kind {
                ConfigFieldKind::Switch => ConfigKind::Switch,
                ConfigFieldKind::Select => ConfigKind::Select,
                ConfigFieldKind::Text | ConfigFieldKind::Unknown => ConfigKind::Text,
            },
            default: field.default.clone(),
            options: field
                .options
                .iter()
                .map(|option| ConfigOption {
                    value: option.value.clone(),
                    label: option.label.clone(),
                })
                .collect(),
        })
        .collect();

    safe_config(fields)
}

fn safe_config(mut fields: Vec<ConfigEntry>) -> Vec<ConfigEntry> {
    let mut keys = BTreeSet::new();

    fields.retain(|field| !field.key.trim().is_empty() && keys.insert(field.key.clone()));

    for field in &mut fields {
        let key = field.key.to_ascii_lowercase();

        if [
            "apikey",
            "api_key",
            "api-key",
            "token",
            "password",
            "secret",
            "credential",
        ]
        .iter()
        .any(|term| key.contains(term))
        {
            field.kind = ConfigKind::Secret;
        }

        if field.kind == ConfigKind::Secret {
            field.default.clear();
            field.options.clear();
        }
    }

    fields
}

fn sorted_values(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .filter(|value| !value.trim().is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod pointer_tests {
    use super::*;

    const LIST: &str = "https://raw.githubusercontent.com/user/market/main/list.json";

    fn response(body: &'static [u8]) -> FetchResponse {
        FetchResponse {
            status: 200,
            status_text: "OK".to_owned(),
            url: LIST.to_owned(),
            redirected: false,
            headers: vec![],
            body: body.into(),
        }
    }

    #[tokio::test]
    async fn marketplace_pointer_fetches_a_direct_list_without_credentials() {
        let list = br#"[{"id":"a","name":"A","version":"1.0.0","type":"anime-torrent-provider","language":"javascript","payloadURI":"a.js"}]"#;
        let (entries, base) =
            fetch_pointer_list(pointer_url(LIST).unwrap(), |request| async move {
                assert_eq!(request.url, LIST);
                assert_eq!(request.method, "GET");
                assert!(request.headers.is_empty());
                assert_eq!(request.redirect, RedirectMode::Error);
                Ok(response(list))
            })
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            source_url("a.js", Some(&base)).unwrap().as_str(),
            "https://raw.githubusercontent.com/user/market/main/a.js"
        );
    }

    #[tokio::test]
    async fn marketplace_pointer_rejects_nested_lists_and_unsafe_targets() {
        for address in [
            "http://example.org/list.json",
            "https://username:password@example.org/list.json",
            "https://example.org/list.json?token=something",
            "https://example.org/list.json#fragment",
            "https://127.0.0.1/list.json",
            "https://[::1]/list.json",
            "https://server.localhost/list.json",
            "/marketplace/list.json",
        ] {
            assert!(matches!(
                pointer_url(address),
                Err(ExtensionError::PointerUrl)
            ));
        }
        let nested = br#"{"akaruMarketplacePointer":1,"name":"Nested","source":"https://example.org/list.json"}"#;
        assert!(matches!(
            fetch_pointer_list(pointer_url(LIST).unwrap(), |_| async {
                Ok(response(nested))
            })
            .await,
            Err(ExtensionError::PointerTarget)
        ));
    }
}
