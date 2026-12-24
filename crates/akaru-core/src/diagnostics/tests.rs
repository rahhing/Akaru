use std::{
    fs,
    num::{NonZeroU64, NonZeroUsize},
    path::PathBuf,
};

use akaru_types::ServerBackend;
use serde_json::{Value, json};
use tempfile::tempdir;
use tracing::{Span, debug, error, field, info, info_span, subscriber::with_default, warn};
use url::Url;

use crate::{
    ProfileSettings,
    diagnostics::{
        DiagnosticServer, ExportError, ExportOptions, LogConfig, export, init, redact, setup,
    },
};

#[test]
fn init_installs_the_startup_subscriber() {
    let temp = tempdir().unwrap();
    let diagnostics = init(temp.path(), LogConfig::default()).unwrap();

    info!(target: "akaru_startup_test", "runtime ready");

    assert!(diagnostics.recent_logs().iter().any(|entry| {
        entry.target == "akaru_startup_test" && entry.fields["message"] == "runtime ready"
    }));
}

#[test]
fn server_fixture_urls_and_bodies_drop_credentials() {
    let plex = include_str!("../../../../fixtures/servers/plex/browse-cache.json");
    let jellyfin = include_str!("../../../../fixtures/servers/jellyfin/sign-in.json");
    let emby = include_str!("../../../../fixtures/servers/emby/playback-lookup.json");

    for fixture in [plex, jellyfin, emby] {
        let clean = redact(fixture, false);

        assert!(!clean.contains("test-token"), "{clean}");
        assert!(!clean.contains("test-password"), "{clean}");
        assert!(!clean.contains("test-secret"), "{clean}");
    }

    let plex: Value = serde_json::from_str(plex).unwrap();
    let emby: Value = serde_json::from_str(emby).unwrap();
    let plex_path = plex
        .as_array()
        .unwrap()
        .iter()
        .find_map(|row| {
            row["response"]["MediaContainer"]["Directory"][0]["key"]
                .as_str()
                .filter(|key| key.contains("X-Plex-Token"))
        })
        .unwrap();
    let emby_path = emby
        .as_array()
        .unwrap()
        .iter()
        .find_map(|row| row["response"]["MediaSources"][0]["TranscodingUrl"].as_str())
        .unwrap();

    assert_eq!(
        redact(&format!("GET https://plex.example.test{plex_path}"), false),
        "GET https://plex.example.test/library/sections/1/folder?parent=42"
    );
    assert_eq!(
        redact(&format!("POST http://media.example.test{emby_path}"), false),
        "POST http://media.example.test/Videos/movie/master.m3u8?MediaSourceId=version-hd"
    );
}

#[test]
fn structured_text_covers_header_values_and_signed_parameters() {
    let lines = [
        r#"headers={"Authorization":"MediaBrowser Client=\"Akaru\", Token=\"fixture-token\"", "X-Emby-Authorization": "Basic another-value"}"#,
        "Authorization: MediaBrowser Client=Akaru, Device=fixture-device, Version=3, Token=fixture-token",
        "Authorization: Basic\n  fixture-token",
        r#"headers: [("X-Emby-Authorization", "MediaBrowser Device=fixture-device, Token=fixture-token")]"#,
        r#"source={{"X-Plex-Token":"fixture-token","AccessToken":"another-value","Pw":"fixture-password"}}"#,
        "GET https://fixture-user:fixture-password@example.test/stream?ApiKey=fixture-token&sig=another-value&foo=42#fixture-fragment",
        "GET https://example.test/stream?%58-Plex-Token=fixture-token&X-Emby-Token=another-value&ACCESS_TOKEN=fixture-password&ToKeN=fixture-fragment",
        "GET /media/stream?%41piKey=fixture-token[padding]&quality=high",
        "GET https://example.test/photo/:/transcode?url=%2Fphoto%3FX-Plex-Token%253Dfixture-token&height=240",
        "GET https://auth.example.test/link?code=fixture-token&clientID=test-client",
        "GET https://example.test/video?X-Amz-Signature=fixture-token&X-Goog-Credential=another-value",
        "failed file:///tmp/sample?api_key=fixture-token",
        "rejected Bearer fixture-token",
        r#""{\"Authorization\":\"MediaBrowser Device=\\\"fixture-device\\\", Token=\\\"fixture-token\\\"\"}""#,
    ];

    for line in lines {
        let clean = redact(line, false);

        for credential in [
            "fixture-token",
            "another-value",
            "fixture-password",
            "fixture-user",
            "fixture-fragment",
            "fixture-device",
        ] {
            assert!(!clean.contains(credential), "{clean}");
        }
    }

    assert!(redact(lines[7], false).contains("quality=high"));
    assert!(redact(lines[8], false).contains("height=240"));
}

#[test]
fn file_paths_are_masked_only_when_requested() {
    let paths = [
        "playing /home/example/Private Movies/Title, Part 1.mkv",
        r#"background="/tmp/Private Images/Backdrop.png""#,
        r#"playing C:\Videos\Private Film.mkv"#,
        r#"retry "./Downloads/Private Film.mkv""#,
        "playing file:///home/example/Private Film.mkv",
        "opening Videos/Private Film.mkv",
    ];

    for path in paths {
        assert!(!redact(path, true).contains("Private"), "{path}");
        assert!(redact(path, false).contains("Private"), "{path}");
    }

    assert_eq!(
        redact(
            "GET https://media.example.test/videos/42?ApiKey=fixture-token",
            true
        ),
        "GET https://media.example.test/videos/42"
    );
}

#[test]
fn sinks_share_redaction_and_bound_file_and_ring_retention() {
    let temp = tempdir().unwrap();
    let config = LogConfig {
        ring_capacity: NonZeroUsize::new(2).unwrap(),
        file_bytes: NonZeroU64::new(1).unwrap(),
        retained_files: NonZeroUsize::new(3).unwrap(),
        ..LogConfig::default()
    };

    let (diagnostics, subscriber) = setup(temp.path(), config).unwrap();

    with_default(subscriber, || {
        let request = info_span!(
            "request",
            Authorization = "Basic auth-credential",
            token = field::Empty
        );
        let _entered = request.enter();

        Span::current().record("token", "span-credential");
        debug!("filtered debug event");

        for tick in 0..5 {
            info!(
                tick,
                api_key = "field-credential",
                path = "/home/example/Private File.mkv",
                "streaming https://media.example.test/Stream?X-Plex-Token=url-credential"
            );
        }
    });

    let logs_dir = temp.path().join("logs");
    let ring = diagnostics.recent_logs();
    let retained = ["akaru.log", "akaru.1.log", "akaru.2.log"];

    assert_eq!(ring.len(), 2);
    assert_eq!(ring[0].fields["tick"], "3");
    assert_eq!(ring[1].fields["tick"], "4");
    assert_eq!(ring[0].spans[0].fields["token"], "[redacted]");
    assert_eq!(ring[0].spans[0].fields["Authorization"], "[redacted]");
    assert_eq!(ring[0].fields["api_key"], "[redacted]");
    assert_eq!(ring[0].fields["path"], "[redacted]");
    assert_eq!(diagnostics.last_file_error(), None);
    assert_eq!(logs_dir.read_dir().unwrap().count(), retained.len());

    for (index, file) in retained.iter().enumerate() {
        let text = fs::read_to_string(logs_dir.join(file)).unwrap();
        let entry: super::LogEntry = serde_json::from_str(&text).unwrap();

        assert!(!text.contains("credential"), "{text}");
        assert!(!text.contains("/home/example"), "{text}");
        assert_eq!(entry.fields["tick"], (4 - index).to_string());

        if let Some(in_ring) = ring.iter().rev().nth(index) {
            assert_eq!(entry, *in_ring);
        }
    }
}

#[test]
fn the_window_of_a_phone_logs_only_errors() {
    let temp = tempdir().unwrap();
    let (diagnostics, subscriber) = setup(temp.path(), LogConfig::default()).unwrap();

    with_default(subscriber, || {
        warn!(target: "winit::platform_impl::ios::window", "ignored on iOS");
        error!(target: "winit::platform_impl::ios::window", "no window");
        warn!(target: "winit::window", "no icon");
    });

    let messages: Vec<_> = diagnostics
        .recent_logs()
        .iter()
        .map(|entry| entry.fields["message"].clone())
        .collect();

    assert_eq!(messages, ["no window", "no icon"]);
}

#[test]
fn export_is_local_sanitized_and_address_opt_in() {
    let temp = tempdir().unwrap();
    let config = LogConfig {
        redact_file_paths: false,
        ..LogConfig::default()
    };

    let (diagnostics, subscriber) = setup(temp.path(), config).unwrap();

    with_default(subscriber, || {
        info!(
            path = "/home/example/Private Media.mkv",
            server_address = "screening-room:8096",
            api_key = "field-credential",
            "retry https://fixture-user:fixture-password@media.example.test:8920/base?ApiKey=url-credential against screening-room and 192.0.2.14"
        );
    });

    let mut settings = ProfileSettings::default();

    settings.interface.banners.background_image =
        Some(PathBuf::from("/home/example/Settings Image.png"));
    settings.interface.banners.banner_opacity = 76;

    let servers = [
        DiagnosticServer {
            kind: ServerBackend::Jellyfin,
            addresses: vec![
                Url::parse("https://fixture-user:fixture-password@media.example.test:8920/base?ApiKey=url-credential#frag").unwrap(),
                Url::parse("http://screening-room:8096").unwrap(),
            ],
        },
        DiagnosticServer { kind: ServerBackend::Plex, addresses: Vec::new() },
    ];

    for include_server_addresses in [false, true] {
        let path = temp
            .path()
            .join(format!("diagnostics-{include_server_addresses}.json"));
        let options = ExportOptions {
            include_server_addresses,
        };

        export(&path, &diagnostics, &settings, &servers, options).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        let report: Value = serde_json::from_str(&text).unwrap();

        for private in [
            "fixture-user",
            "fixture-password",
            "url-credential",
            "field-credential",
            "/home/example",
            "Settings Image",
            "Private Media",
        ] {
            assert!(!text.contains(private), "{text}");
        }

        for address in ["media.example.test", "screening-room", "192.0.2.14"] {
            assert_eq!(text.contains(address), include_server_addresses, "{text}");
        }

        assert_eq!(
            report["app"],
            json!({ "name": "Akaru", "version": env!("CARGO_PKG_VERSION") })
        );
        assert!(report["platform"]["name"].is_string());
        assert!(report["platform"]["version"].is_string());
        assert_eq!(
            report["settings"]["interface"]["banners"]["banner_opacity"],
            76
        );
        assert_eq!(report["logs"].as_array().unwrap().len(), 1);
        assert_eq!(report["servers"][0]["kind"], "jellyfin");
        assert_eq!(report["servers"][1]["kind"], "plex");

        if include_server_addresses {
            assert_eq!(
                report["servers"][0]["addresses"][0],
                "https://media.example.test:8920/base"
            );
        } else {
            assert_eq!(report["servers"][0], json!({"kind":"jellyfin"}));
        }

        assert!(matches!(
            export(&path, &diagnostics, &settings, &servers, options),
            Err(ExportError::Save(error)) if error.kind() == std::io::ErrorKind::AlreadyExists
        ));
    }
}
