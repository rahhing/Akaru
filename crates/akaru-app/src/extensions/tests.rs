use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use akaru_ext_seanime::types::ProviderSettings;
use akaru_market::{ExtensionTrust, TrustedKey, sha256_hex};
use akaru_net::{AddressPolicy, ClientProfile, akaru_user_agent};
use minisign::{KeyAlgorithm, KeyPair, sign};
use parking_lot::Mutex;
use serde_json::json;

use crate::{
    App, MangaMatch, MangaPage,
    extensions::{
        ExtensionChange, ExtensionError, ExtensionsProfile, PAYLOADS, repository::Catalogs,
    },
};

#[path = "episode_playback.rs"]
mod episode_playback;

const ID: &str = "example.archive";
const PROVIDER: &str = r#"class Provider {
    getSettings() { return { canSmartSearch: "{{mirror}}" === "secondary" }; }
    search() { return []; }
}"#;

#[derive(Clone)]
struct Reply {
    body: Vec<u8>,
    etag: Option<String>,
}

type Responses = Arc<Mutex<BTreeMap<String, Reply>>>;
type Requests = Arc<Mutex<Vec<(String, Option<String>)>>>;

struct RepositoryServer {
    address: SocketAddr,
    responses: Responses,
    requests: Requests,
    thread: Option<JoinHandle<()>>,
}

impl RepositoryServer {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let responses = Responses::default();
        let requests = Requests::default();
        let shared_responses = responses.clone();
        let shared_requests = requests.clone();

        let thread = thread::spawn(move || {
            for stream in listener.incoming() {
                let stream = stream.unwrap();

                if !respond(stream, &shared_responses, &shared_requests) {
                    break;
                }
            }
        });

        Self {
            address,
            responses,
            requests,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    fn set(&self, path: &str, body: impl Into<Vec<u8>>, etag: Option<&str>) {
        self.responses.lock().insert(
            path.to_owned(),
            Reply {
                body: body.into(),
                etag: etag.map(str::to_owned),
            },
        );
    }

    fn publish(&self, pair: &KeyPair, version: &str, domain: &str, scope: &str) {
        self.publish_index(pair, version, index(version, domain, scope));
        self.set("/provider.js", PROVIDER, None);
    }

    fn publish_index(&self, pair: &KeyPair, version: &str, index: Vec<u8>) {
        let signature = sign(
            Some(&pair.pk),
            &pair.sk,
            index.as_slice(),
            Some("Local fixture"),
            None,
        )
        .unwrap();

        self.set("/index.json", index, Some(&format!("\"{version}\"")));
        self.set("/index.json.minisig", signature.into_string(), None);
    }
}

impl Drop for RepositoryServer {
    fn drop(&mut self) {
        drop(TcpStream::connect(self.address));

        self.thread.take().unwrap().join().unwrap();
    }
}

fn respond(mut stream: TcpStream, responses: &Responses, requests: &Requests) -> bool {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();

    let mut reader = BufReader::new(&stream);
    let mut line = String::new();

    if reader.read_line(&mut line).unwrap() == 0 {
        return false;
    }

    let path = line.split_ascii_whitespace().nth(1).unwrap().to_owned();
    let mut etag = None;
    let mut agent = None;

    loop {
        line.clear();

        if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
            break;
        }

        if let Some((header, value)) = line.trim().split_once(':') {
            if header.eq_ignore_ascii_case("if-none-match") {
                etag = Some(value.trim().to_owned());
            }
            if header.eq_ignore_ascii_case("user-agent") {
                agent = Some(value.trim().to_owned());
            }
        }
    }

    assert_eq!(agent.as_deref(), Some(akaru_user_agent().as_str()));

    requests.lock().push((path.clone(), etag.clone()));

    match responses.lock().get(&path).cloned() {
        Some(reply) if reply.etag.is_some() && reply.etag == etag => {
            write!(
                stream,
                "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
        Some(reply) => {
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n",
                reply.body.len()
            )
            .unwrap();

            if let Some(etag) = reply.etag {
                write!(stream, "ETag: {etag}\r\n").unwrap();
            }

            stream.write_all(b"\r\n").unwrap();
            stream.write_all(&reply.body).unwrap();
        }
        None => {
            write!(
                stream,
                "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        }
    }

    true
}

fn index(version: &str, domain: &str, scope: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "format": 1, "name": "Fixture archive", "generatedAt": "", "generator": "fixture",
        "seanimeCompatVersion": "1", "entries": [{
            "id": ID, "name": "Archive", "version": version, "kind": "anime-torrent-provider", "runtime": "js",
            "authors": ["Fixture"], "languages": ["en"], "compat": {"level": "compatible"},
            "permissions": {"networkDomains": [domain], "declared": [scope]},
            "config": [
                {"key": "mirror", "label": "Mirror", "type": "select", "default": "primary",
                    "options": [{"value": "primary", "label": "Primary"}, {"value": "secondary", "label": "Secondary"}]},
                {"key": "accessToken", "label": "Access token", "type": "secret", "default": "never-retained"}
            ],
            "upstream": {
                "ecosystem": "seanime", "id": "archive", "version": version, "language": "javascript",
                "payloadUri": "/provider.js", "payloadSha256": sha256_hex(PROVIDER.as_bytes()),
                "payloadBytes": PROVIDER.len(), "sourceList": ""
            },
            "upstreamStatus": {"working": true, "broken": false, "deprecated": false, "stars": 0},
            "verification": {"checkedAt": "", "loaded": true, "settings": true, "methods": []}
        }]
    })).unwrap()
}

fn key(pair: &KeyPair) -> TrustedKey {
    TrustedKey {
        name: "Fixture archive".to_owned(),
        public_key: pair.pk.to_base64(),
    }
}

async fn profile() -> (App, ExtensionsProfile) {
    let mut app = App::synthetic().unwrap();

    let user = app
        .create_profile("Fixture".to_owned(), None)
        .await
        .unwrap();

    app.extensions.catalogs = Arc::new(Catalogs::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    }));
    app.switch_profile(user.id, None).await.unwrap();

    let profile = app.extensions().unwrap();

    (app, profile)
}

// Include real TypeScript, escaped characters and surrounding whitespace: the
// pin is over the decoded script bytes, not trimmed text or the JSON wrapper.
const MANGA: &str = r#"
class Provider {
    getSettings() { return { supportsMultiLanguage: true }; }
    search(opts: { query: string }) { return [{ id: "book", title: opts.query }]; }
    findChapters(id: string) { return [{ id: id + "-one", chapter: "1" }]; }
    findChapterPages(id: string) { return [{ url: "https://pages.example/" + id + ".png", index: 1 }]; }
}
"#;

fn inline_index() -> serde_json::Value {
    let mut index: serde_json::Value =
        serde_json::from_slice(&index("1.0.0", "pages.example", "storage")).unwrap();
    let entry = &mut index["entries"][0];
    entry["kind"] = json!("manga-provider");
    entry["runtime"] = json!("seanime-js");
    entry["config"] = json!([]);
    entry["upstream"]["language"] = json!("typescript");
    entry["upstream"]["manifestUri"] = json!("inline.json");
    entry["upstream"]["payloadUri"] = json!("");
    entry["upstream"]["payloadSha256"] = json!(sha256_hex(MANGA.as_bytes()));
    entry["upstream"]["payloadBytes"] = json!(MANGA.len());
    index
}

fn inline_manifest() -> serde_json::Value {
    json!({
        "id": "archive", "version": "1.0.0", "type": "manga-provider",
        "language": "TypeScript", "payload": MANGA,
        "permissions": ["unexpected"], "payloadURI": "other.js",
        "userConfig": {"fields": [{"name": "other", "type": "text", "label": "Other"}]}
    })
}

#[tokio::test]
async fn bundled_inline_providers_are_reviewable_without_installing() {
    let (app, profile) = profile().await;
    let snapshot = profile.snapshot().unwrap();
    let mut found_mangapill = false;
    for offer in &snapshot.marketplace {
        assert_eq!(offer.trust, ExtensionTrust::Bundled);
        if offer.broken || offer.deprecated {
            assert!(!offer.available, "{}", offer.id);
        } else if offer.public_network && offer.compatibility == "compatible" {
            assert!(offer.available, "{}", offer.id);
            assert!(offer.source_link.starts_with("https://"), "{}", offer.id);
            found_mangapill |= offer.id == "seanime.mangapill";
        }
    }
    assert!(found_mangapill);
    assert!(snapshot.installed.is_empty());
    assert!(app.manga_providers().unwrap().is_empty());
}

#[tokio::test]
async fn inline_references_do_not_override_source_or_capability_restrictions() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (_app, profile) = profile().await;
    let mut index = inline_index();
    let mut entries = Vec::new();
    for (field, value) in [
        ("/upstream/payloadSha256", json!("not-a-hash")),
        ("/upstream/manifestUri", json!("file:///provider.json")),
        ("/upstream/manifestUri", json!("")),
        ("/upstream/payloadUri", json!("file:///provider.js")),
        ("/upstream/language", json!("go")),
        ("/upstream/ecosystem", json!("unknown")),
        ("/upstream/version", json!("9.0.0")),
        ("/upstream/id", json!("")),
        ("/upstreamStatus/broken", json!(true)),
        ("/upstreamStatus/deprecated", json!(true)),
        ("/compat/level", json!("requires-browser")),
        ("/kind", json!("plugin")),
    ] {
        let mut entry = index["entries"][0].clone();
        entry["id"] = json!(format!("test.{}", entries.len()));
        *entry.pointer_mut(field).unwrap() = value;
        entries.push(entry);
    }
    let count = entries.len();
    index["entries"] = json!(entries);
    fixture.publish_index(&signing, "1.0.0", index.to_string().into_bytes());
    let repo = profile
        .add_repository(&fixture.url("/index.json"), Some(key(&signing)))
        .await
        .unwrap();
    let snapshot = profile.snapshot().unwrap();
    let blocked = snapshot
        .marketplace
        .iter()
        .filter(|entry| entry.repository == repo.id)
        .collect::<Vec<_>>();
    assert_eq!(blocked.len(), count);
    for offer in blocked {
        assert!(!offer.available, "{}", offer.id);
        assert!(matches!(
            profile.prepare_install(&repo.id, &offer.id).await,
            Err(ExtensionError::Unsupported)
        ));
    }
    assert_eq!(fixture.requests.lock().len(), 2, "only index and signature");
}

#[tokio::test]
async fn pinned_inline_manga_requires_consent_and_reaches_reader() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (app, profile) = profile().await;
    fixture.publish_index(&signing, "1.0.0", inline_index().to_string().into_bytes());
    fixture.set("/inline.json", inline_manifest().to_string(), None);
    let repo = profile
        .add_repository(&fixture.url("/index.json"), Some(key(&signing)))
        .await
        .unwrap();
    assert!(
        !fixture
            .requests
            .lock()
            .iter()
            .any(|(path, _)| path == "/inline.json")
    );

    let consent = profile.prepare_install(&repo.id, ID).await.unwrap();
    assert_eq!(consent.entry().source_link, fixture.url("/inline.json"));
    assert_eq!(consent.permission_diff().added_domains, ["pages.example"]);
    assert_eq!(consent.permission_diff().added_scopes, ["storage"]);
    assert!(consent.entry().config.is_empty());
    assert!(profile.snapshot().unwrap().installed.is_empty());
    assert!(app.manga_providers().unwrap().is_empty());
    profile.approve(consent).unwrap();
    assert_eq!(app.manga_providers().unwrap()[0].id, ID);
    assert!(matches!(profile.settings(ID).await.unwrap().provider,
        Some(ProviderSettings::MangaProvider(settings)) if settings.supports_multi_language));

    let hits = app
        .manga_provider_search(ID, "Comet".into(), 2025)
        .await
        .unwrap();
    assert_eq!(hits[0].title, "Comet");
    let chapters = app
        .manga_chapters(&MangaMatch {
            provider: hits[0].provider.clone(),
            title: hits[0].id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(chapters[0].number, "1");
    let pages = app.manga_pages(chapters[0].source.clone()).await.unwrap();
    assert!(
        matches!(pages.as_slice(), [MangaPage::Remote(file)] if file.url.as_str() == "https://pages.example/book-one.png")
    );

    profile.disable(ID).unwrap();
    let enable = profile.prepare_enable(ID).unwrap();
    assert!(app.manga_providers().unwrap().is_empty());
    profile.approve(enable).unwrap();
    assert_eq!(app.manga_providers().unwrap()[0].id, ID);
    assert_eq!(
        fixture
            .requests
            .lock()
            .iter()
            .filter(|(path, _)| path == "/inline.json")
            .count(),
        1
    );
}

#[tokio::test]
async fn pinned_inline_rejects_replaced_scripts_metadata_and_secondary_urls() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (_app, profile) = profile().await;
    fixture.publish_index(&signing, "1.0.0", inline_index().to_string().into_bytes());
    let repo = profile
        .add_repository(&fixture.url("/index.json"), Some(key(&signing)))
        .await
        .unwrap();
    for (field, value) in [
        ("id", "other"),
        ("version", "1.1.0"),
        ("language", "JavaScript"),
        ("type", "anime-torrent-provider"),
    ] {
        let mut manifest = inline_manifest();
        manifest[field] = json!(value);
        fixture.set("/inline.json", manifest.to_string(), None);
        assert!(
            matches!(
                profile.prepare_install(&repo.id, ID).await,
                Err(ExtensionError::ManifestIdentity)
            ),
            "{field}"
        );
    }
    let mut manifest = inline_manifest();
    manifest["payload"] = json!(MANGA.trim());
    fixture.set("/inline.json", manifest.to_string(), None);
    assert!(matches!(
        profile.prepare_install(&repo.id, ID).await,
        Err(ExtensionError::Integrity(_))
    ));
    manifest["payload"] = json!("");
    fixture.set("/inline.json", manifest.to_string(), None);
    assert!(matches!(
        profile.prepare_install(&repo.id, ID).await,
        Err(ExtensionError::MissingPayload)
    ));
    assert!(
        !fixture
            .requests
            .lock()
            .iter()
            .any(|(path, _)| path == "/other.js")
    );
    assert!(profile.snapshot().unwrap().installed.is_empty());
}

#[tokio::test]
async fn install_update_disable_enable_and_uninstall_a_signed_provider() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (_app, profile) = profile().await;

    fixture.publish(&signing, "1.0.0", "archive.example", "storage");

    let url = fixture.url("/index.json");
    let repository = profile
        .add_repository(&url, Some(key(&signing)))
        .await
        .unwrap();
    let consent = profile.prepare_install(&repository.id, ID).await.unwrap();
    let stale = profile.prepare_install(&repository.id, ID).await.unwrap();

    assert_eq!(repository.trust, ExtensionTrust::TrustedRepository);
    assert_eq!(consent.operation(), ExtensionChange::Install);
    assert_eq!(consent.permission_diff().added_domains, ["archive.example"]);
    assert!(profile.snapshot().unwrap().installed.is_empty());

    profile.approve(consent).unwrap();

    assert!(matches!(
        profile.approve(stale),
        Err(ExtensionError::ConsentExpired)
    ));
    assert!(profile.snapshot().unwrap().installed[0].enabled);

    profile
        .set_preference(ID, "mirror", Some("secondary"))
        .unwrap();
    profile
        .set_preference(ID, "accessToken", Some("fixture-secret"))
        .unwrap();

    let settings = profile.settings(ID).await.unwrap();
    let secret = profile.secret_id(ID, "accessToken").unwrap();
    let record = profile.read().unwrap();

    assert!(matches!(
        settings.provider, Some(ProviderSettings::AnimeTorrentProvider(settings)) if settings.can_smart_search
    ));
    assert!(
        settings
            .preferences
            .iter()
            .any(|field| field.has_secret && field.value.is_none())
    );
    assert_eq!(record.installed[ID].preferences.len(), 1);
    assert!(record.installed[ID].entry.config[1].default.is_empty());
    assert!(profile.store.secrets.get(&secret).unwrap().is_some());
    assert_eq!(profile.refresh().await.unwrap().update_count(), 0);
    assert!(
        fixture
            .requests
            .lock()
            .contains(&("/index.json".to_owned(), Some("\"1.0.0\"".to_owned())))
    );

    fixture.publish(&signing, "1.1.0", "cdn.example", "notification");

    assert_eq!(profile.refresh().await.unwrap().update_count(), 1);

    let update = profile.prepare_update(ID).await.unwrap();

    assert_eq!(update.previous_version(), Some("1.0.0"));
    assert_eq!(update.permission_diff().added_domains, ["cdn.example"]);
    assert_eq!(
        update.permission_diff().removed_domains,
        ["archive.example"]
    );
    assert_eq!(update.permission_diff().added_scopes, ["notification"]);
    assert_eq!(update.permission_diff().removed_scopes, ["storage"]);
    assert_eq!(
        profile.snapshot().unwrap().installed[0].entry.version,
        "1.0.0"
    );

    profile.approve(update).unwrap();
    profile.disable(ID).unwrap();

    assert_eq!(profile.snapshot().unwrap().update_count(), 0);
    assert!(!profile.snapshot().unwrap().installed[0].enabled);
    assert!(profile.settings(ID).await.unwrap().provider.is_none());

    let enable = profile.prepare_enable(ID).unwrap();

    assert_eq!(enable.operation(), ExtensionChange::Enable);

    profile.approve(enable).unwrap();

    assert!(profile.snapshot().unwrap().installed[0].enabled);
    assert_eq!(
        profile.preferences(ID).unwrap()[0].value.as_deref(),
        Some("secondary")
    );

    profile.uninstall(ID).unwrap();

    let read = profile.store.database.read().unwrap();

    assert!(profile.snapshot().unwrap().installed.is_empty());
    assert!(profile.store.secrets.get(&secret).unwrap().is_none());
    assert!(
        read.open(&PAYLOADS)
            .unwrap()
            .get(profile.payload_key(ID).as_str())
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn rejects_bad_signatures_and_replaced_payloads() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let foreign = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (_app, profile) = profile().await;
    let url = fixture.url("/index.json");

    fixture.publish(&foreign, "1.0.0", "archive.example", "storage");

    assert!(matches!(
        profile.add_repository(&url, Some(key(&signing))).await,
        Err(ExtensionError::Signature(_))
    ));
    assert!(matches!(
        profile.add_repository(&url, None).await,
        Err(ExtensionError::MissingKey)
    ));
    assert_eq!(profile.snapshot().unwrap().repositories.len(), 1);
    assert!(
        !fixture
            .requests
            .lock()
            .iter()
            .any(|(path, _)| path == "/provider.js")
    );

    fixture.publish(&signing, "1.0.0", "archive.example", "storage");
    fixture.set("/provider.js", "different content", None);

    let repository = profile
        .add_repository(&url, Some(key(&signing)))
        .await
        .unwrap();

    assert!(matches!(
        profile.prepare_install(&repository.id, ID).await,
        Err(ExtensionError::Integrity(_))
    ));

    fixture.publish(&foreign, "1.1.0", "archive.example", "storage");

    let refreshed = profile.refresh().await.unwrap();

    assert!(matches!(
        refreshed.failures[0].error,
        ExtensionError::Signature(_)
    ));
    assert!(
        !refreshed
            .marketplace
            .iter()
            .any(|entry| entry.repository == repository.id)
    );
    assert!(profile.snapshot().unwrap().installed.is_empty());
}

#[tokio::test]
async fn resolves_seanime_manifests_and_removes_repositories_per_profile() {
    let fixture = RepositoryServer::new();
    let (app, first) = profile().await;
    let first_id = app.active_profile().unwrap().id;
    let other = app
        .create_profile("Other fixture".to_owned(), None)
        .await
        .unwrap();

    fixture.set("/list.json", r#"[{
        "id":"archive", "name":"Community archive", "version":"1.0", "type":"anime-torrent-provider",
        "language":"JavaScript", "manifestURI":"manifest.json", "payloadURI":"listing-provider.js", "lang":"EN"
    },{
        "id":"branch", "name":"Community branch", "version":"1.0", "type":"anime-torrent-provider",
        "language":"JavaScript", "manifestURI":"branch.json", "payloadURI":""
    }]"#, None);
    fixture.set("/manifest.json", r#"{
        "id":"archive", "name":"Community archive", "version":"1.0.0", "type":"anime-torrent-provider",
        "language":"JavaScript", "payloadURI":"provider.js",
        "userConfig":{"fields":[{"type":"text","name":"mirror","label":"Mirror","default":"primary"}]}
    }"#, None);
    fixture.set(
        "/branch.json",
        r#"{
        "id":"branch", "name":"Community branch", "version":"1.0", "type":"anime-torrent-provider",
        "language":"JavaScript", "payloadURI":"provider.js"
    }"#,
        None,
    );
    fixture.set("/provider.js", PROVIDER, None);

    let url = fixture.url("/list.json");
    let repository = first.add_repository(&url, None).await.unwrap();
    let consent = first
        .prepare_install(&repository.id, "seanime.archive")
        .await
        .unwrap();
    let branch = first
        .prepare_install(&repository.id, "seanime.branch")
        .await
        .unwrap();

    assert_eq!(consent.entry().trust, ExtensionTrust::Unverified);
    assert_eq!(consent.entry().compatibility, "compatible");
    assert_eq!(consent.entry().config[0].key, "mirror");
    assert_eq!(branch.entry().source_link, fixture.url("/provider.js"));
    assert!(matches!(
        first.add_repository(&url, None).await,
        Err(ExtensionError::RepositoryExists)
    ));

    first.approve(consent).unwrap();
    app.switch_profile(other.id, None).await.unwrap();

    let second = app.extensions().unwrap();

    assert!(matches!(
        first.snapshot(),
        Err(ExtensionError::ProfileClosed)
    ));
    assert_eq!(second.snapshot().unwrap().repositories.len(), 1);
    assert!(second.snapshot().unwrap().installed.is_empty());

    app.switch_profile(first_id, None).await.unwrap();

    let first = app.extensions().unwrap();

    first.remove_repository(&repository.id).unwrap();

    let snapshot = first.refresh().await.unwrap();

    assert!(snapshot.installed[0].repository_removed);
    assert_eq!(snapshot.repositories.len(), 1);
    assert!(
        !snapshot
            .marketplace
            .iter()
            .any(|entry| entry.repository == repository.id)
    );
    assert!(matches!(
        first.prepare_update("seanime.archive").await,
        Err(ExtensionError::NoUpdate)
    ));
}

#[tokio::test]
async fn persisted_manifest_and_repository_query_restore_from_separate_stores() {
    let fixture = RepositoryServer::new();
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(crate::MemorySecretStore::default());
    let config = crate::StartConfig {
        database_path: folder.path().join("catalog.db"),
        synthetic_catalog: true,
    };

    let mut app = App::start(config.clone(), secrets.clone()).await.unwrap();

    let selected = app
        .create_profile("Local fixture".to_owned(), None)
        .await
        .unwrap();
    let hash = sha256_hex(PROVIDER.as_bytes());
    let manifest = format!(
        r#"
id = "example.archive"
name = "Archive"
version = "1.0.0"
kind = "anime-torrent-provider"
api = 1
runtime = "js"
entry = "provider.js"
languages = ["en"]
authors = ["Fixture"]

[permissions]
scopes = ["storage"]

[[config]]
key = "limit"
label = "Result limit"
type = "number"
default = 24

[integrity]
sha256 = "{hash}"
"#
    );
    let local = ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    };
    let path = "/manifest.toml?key=fixture-query";
    let url = fixture.url(path);

    fixture.set(path, manifest, Some("\"manifest\""));
    fixture.set("/provider.js", PROVIDER, None);
    app.extensions.catalogs = Arc::new(Catalogs::new(local.clone()));
    app.switch_profile(selected.id.clone(), None).await.unwrap();

    let profile = app.extensions().unwrap();
    let repository = profile.add_repository(&url, None).await.unwrap();

    let consent = profile.prepare_install(&repository.id, ID).await.unwrap();
    let secret = profile.repository_secret(&repository.id).unwrap();

    assert_eq!(repository.url, fixture.url("/manifest.toml"));
    assert_eq!(consent.permission_diff().added_scopes, ["storage"]);
    assert_eq!(consent.entry().config[0].default, "24");
    assert_eq!(
        profile
            .store
            .secrets
            .get(&secret)
            .unwrap()
            .unwrap()
            .expose(),
        b"key=fixture-query"
    );

    profile.approve(consent).unwrap();
    profile.set_preference(ID, "limit", Some("12")).unwrap();

    let record = profile.read().unwrap();

    assert!(
        !serde_json::to_string(&record)
            .unwrap()
            .contains("fixture-query")
    );

    drop(profile);
    app.shutdown().await;
    drop(app);

    let mut reopened = App::start(config, secrets).await.unwrap();

    reopened.extensions.catalogs = Arc::new(Catalogs::new(local));
    reopened.switch_profile(selected.id, None).await.unwrap();

    let profile = reopened.extensions().unwrap();
    let snapshot = profile.refresh().await.unwrap();

    assert!(snapshot.failures.is_empty());
    assert_eq!(snapshot.installed[0].entry.id, ID);
    assert_eq!(
        profile.preferences(ID).unwrap()[0].value.as_deref(),
        Some("12")
    );

    profile.remove_repository(&repository.id).unwrap();

    assert!(profile.store.secrets.get(&secret).unwrap().is_none());
}

#[tokio::test]
async fn marketplace_pointer_cannot_replace_a_signed_index() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (_app, profile) = profile().await;
    fixture.set(
        "/repository.json",
        br#"{"akaruMarketplacePointer":1,"name":"Marketplace","source":"https://example.org/list.json"}"#,
        None,
    );

    assert!(matches!(
        profile
            .add_repository(&fixture.url("/repository.json"), Some(key(&signing)))
            .await,
        Err(ExtensionError::Signature(
            akaru_market::SignatureError::Untrusted
        ))
    ));
    assert_eq!(fixture.requests.lock().len(), 1);
}

#[path = "../streaming/torrents/provider_tests.rs"]
mod release_search;
