//! Optional, synthetic data producer for the native Slint release-browser review.
//! This is an app-unit-test module, not an exported way to relax the URL policy.
use super::*;
use crate::{MemorySecretStore, StartConfig};

const RELEASES: &str = r#"
class Provider {
    getSettings() { return { canSmartSearch: true }; }
    search(opts) { return [{ name: opts.query + " - 12.mkv", episodeNumber: 12 }]; }
    smartSearch(opts) {
        if (opts.batch) return [];
        const ep = opts.episodeNumber;
        return [720,1080,480].map((p,i) => ({
            name: "[North] " + opts.query + " - " + String(ep).padStart(2, "0") + " [" + p + "p HEVC].mkv",
            episodeNumber: ep, resolution: p+"p", releaseGroup: "North",
            seeders: [5,2,14][i], date: "2025-01-0" + (i+1), size: p*1000000,
            formattedSize: p+" MB", isBestRelease: i===1
        }));
    }
}"#;

#[tokio::test]
#[ignore = "writes a signed synthetic profile for the matching native Slint review"]
async fn create_signed_playback_review_profile() {
    let output = std::path::PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap())
        .join("fixture-profile");
    // Never open or overwrite an existing profile, even on a repeated run.
    std::fs::create_dir(&output).unwrap();
    let config = StartConfig {
        database_path: output.join("synthetic.redb"),
        synthetic_catalog: true,
    };
    let mut app = App::start(config, Arc::new(MemorySecretStore::default()))
        .await
        .unwrap();
    if app.active_profile().is_none() {
        let user = app.create_profile("Fixture".into(), None).await.unwrap();
        app.switch_profile(user.id, None).await.unwrap();
    }
    app.extensions.catalogs = Arc::new(Catalogs::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    }));
    let profile = app.extensions().unwrap();
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let mut catalog = inline_index();
    let base: serde_json::Value =
        serde_json::from_slice(&index("1.0.0", "archive.example", "storage")).unwrap();
    let mut provider = base["entries"][0].clone();
    provider["id"] = json!("fixture.north");
    provider["name"] = json!("North");
    provider["config"] = json!([]);
    provider["upstream"]["id"] = json!("north");
    provider["upstream"]["payloadSha256"] = json!(sha256_hex(RELEASES.as_bytes()));
    provider["upstream"]["payloadBytes"] = json!(RELEASES.len());
    catalog["entries"].as_array_mut().unwrap().push(provider);
    fixture.set("/provider.js", RELEASES, None);
    fixture.set("/inline.json", inline_manifest().to_string(), None);
    fixture.publish_index(&signing, "1.0.0", catalog.to_string().into_bytes());
    let repo = profile
        .add_repository(&fixture.url("/index.json"), Some(key(&signing)))
        .await
        .unwrap();
    for id in [ID, "fixture.north"] {
        let consent = profile.prepare_install(&repo.id, id).await.unwrap();
        profile.approve(consent).unwrap();
    }
    assert_eq!(profile.snapshot().unwrap().installed.len(), 2);
    assert_eq!(app.manga_providers().unwrap()[0].id, ID);
}
