use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_secrets::MemorySecretStore;
use akaru_servers::Endpoint;
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, Uri},
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

use super::{PLEX_SIGN_IN, Replay, key, recording, start};
use crate::{
    App, BingeCountdown, HistoryProvider, MediaDuration, NextAction, PlayOptions,
    PlaybackEvent::{self, *},
    PlaybackProgress, PlaybackSession, ServerId, SignInState,
    media::MediaOptions,
};

#[derive(Debug, Default)]
struct History {
    reports: Vec<(String, u64, String)>,
    armed: Option<String>,
    plays: usize,
    scrobbles: usize,
    fail_next: bool,
    fail_mark: bool,
    offline: Vec<(u64, String)>,
}

struct Pms {
    app: App,
    server: ServerId,
    history: Arc<Mutex<History>>,
    directory: tempfile::TempDir,
}

async fn serve(
    State((history, threshold)): State<(Arc<Mutex<History>>, u64)>,
    method: Method,
    headers: HeaderMap,
    uri: Uri,
) -> (axum::http::StatusCode, Json<Value>) {
    use axum::http::StatusCode;

    let query = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .collect::<HashMap<_, _>>();
    let mut history = history.lock();

    let data = match uri.path() {
        "/identity" | "/" => json!({"machineIdentifier":"plex-server","version":"1.43.0"}),
        "/:/prefs" => {
            json!({"Setting":[{"id":"LibraryVideoPlayedThreshold","value":threshold.to_string()}]})
        }
        "/library/metadata/42" => {
            json!({"Metadata":[{"ratingKey":"42","type":"episode","title":"Fixture episode","index":1,"parentIndex":1,"duration":100000,"Media":[{"id":11,"Part":[{"key":"/library/parts/55/file.mkv","id":55,"duration":100000}]}]}]})
        }
        "/:/timeline" => {
            assert_eq!(method, Method::POST);
            assert_eq!(headers["x-plex-product"], "Akaru");
            assert_eq!(headers["x-plex-token"], "test-server-token");
            assert!(!headers["x-plex-client-identifier"].is_empty());
            assert_eq!(query["ratingKey"], "42");
            assert_eq!(query["key"], "/library/metadata/42");
            assert_eq!(query["duration"], "100000");

            if std::mem::take(&mut history.fail_next) {
                return (StatusCode::BAD_REQUEST, Json(json!({})));
            }

            let session = headers
                .get("x-plex-session-identifier")
                .map(|s| s.to_str().unwrap())
                .unwrap_or_default()
                .to_owned();
            let time = query["time"].parse::<u64>().unwrap();
            let state = query["state"].to_string();

            if query.contains_key("offline") {
                assert_eq!(query["offline"], "1");
                assert_eq!(query["continuing"], "0");

                history.offline.push((time, query["updated"].to_string()));
            }
            if time >= threshold * 1000 {
                if history.armed.as_ref() == Some(&session) {
                    history.plays += 1;
                    history.armed = None;
                }
            } else if time > 0 {
                history.armed = Some(session.clone());
            }
            if state == "stopped" {
                history.armed = None;
            }
            history.reports.push((state, time, session));
            json!({})
        }
        "/:/scrobble" => {
            assert_eq!(method, Method::GET);
            assert_eq!(query["key"], "42");
            assert_eq!(query["identifier"], "com.plexapp.plugins.library");

            if std::mem::take(&mut history.fail_mark) {
                return (StatusCode::BAD_REQUEST, Json(json!({})));
            }

            history.plays += 1;
            history.scrobbles += 1;
            json!({})
        }
        _ => return (StatusCode::NOT_FOUND, Json(json!({}))),
    };
    (StatusCode::OK, Json(json!({"MediaContainer":data})))
}

impl Pms {
    async fn new(threshold: u64) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let history = Arc::new(Mutex::new(History::default()));
        let router = Router::new()
            .fallback(serve)
            .with_state((history.clone(), threshold));

        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let mut steps = recording(PLEX_SIGN_IN);

        steps[3]["response"][1]["connections"] =
            json!([{"uri":base,"address":"127.0.0.1","local":true,"relay":false}]);

        let account = Replay::start(&serde_json::to_string(&steps).unwrap());
        let endpoint = Endpoint::lan_http(account.base.join("/api/v2").unwrap());

        let app = start(
            directory.path(),
            Arc::new(MemorySecretStore::default()),
            MediaOptions {
                plex: Some((
                    endpoint.clone(),
                    endpoint,
                    account.base.join("/auth").unwrap(),
                )),
                ..Default::default()
            },
        )
        .await;
        let SignInState::PlexPin { id, .. } = app.start_plex_sign_in().await.unwrap() else {
            panic!()
        };

        app.poll_sign_in(id.clone()).await.unwrap();

        let SignInState::ChoosePlexServer { resources, .. } =
            app.poll_sign_in(id.clone()).await.unwrap()
        else {
            panic!()
        };
        let server = app
            .select_plex_server(id, resources[0].id.clone(), true)
            .await
            .unwrap()
            .id;

        account.finish();

        Self {
            app,
            server,
            history,
            directory,
        }
    }

    async fn play(&self) -> PlaybackSession {
        self.app
            .prepare_playback(key(&self.server, "42"), PlayOptions::default())
            .await
            .unwrap()
    }

    fn check(&self, plays: usize, scrobbles: usize, stop: u64) {
        let history = self.history.lock();

        assert_eq!(
            (history.plays, history.scrobbles),
            (plays, scrobbles),
            "{history:?}"
        );
        assert_eq!(
            history
                .reports
                .iter()
                .filter(|(state, _, _)| state == "stopped")
                .map(|(_, time, _)| *time)
                .collect::<Vec<_>>(),
            [stop],
            "{history:?}"
        );
    }
}

fn progress(seconds: u64) -> PlaybackProgress {
    PlaybackProgress {
        position: MediaDuration::from_millis(seconds * 1000),
        duration: Some(MediaDuration::from_millis(100000)),
        ..Default::default()
    }
}

async fn send(playback: &PlaybackSession, events: &[(PlaybackEvent, u64)]) {
    for &(event, seconds) in events {
        playback.report(event, progress(seconds)).await.unwrap();
    }
}

#[tokio::test]
async fn natural_end_counts_once_across_the_last_heartbeat_and_repeated_completion() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;

    send(
        &playback,
        &[
            (Started, 0),
            (Playing, 10),
            (Playing, 91),
            (Completed, 100),
            (Completed, 100),
        ],
    )
    .await;
    pms.check(1, 0, 100000);
}

#[tokio::test]
async fn close_uses_the_server_threshold_and_keeps_resume_below_it() {
    let pms = Pms::new(95).await;
    let playback = pms.play().await;

    send(&playback, &[(Started, 20), (Stopped, 93)]).await;
    pms.check(0, 0, 93000);

    let pms = Pms::new(80).await;
    let playback = pms.play().await;

    send(&playback, &[(Started, 0), (Stopped, 80)]).await;
    pms.check(1, 1, 80000);
}

#[tokio::test]
async fn seek_from_zero_or_a_failed_positive_sample_needs_one_scrobble() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;

    send(&playback, &[(Started, 0)]).await;
    pms.history.lock().fail_next = true;

    assert!(playback.report(Playing, progress(10)).await.is_err());

    send(&playback, &[(Seeked, 100), (Completed, 100)]).await;
    pms.check(1, 1, 100000);
}

#[tokio::test]
async fn seek_past_threshold_after_positive_progress_does_not_double_count() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;

    send(
        &playback,
        &[(Started, 10), (Paused, 20), (Seeked, 98), (Completed, 98)],
    )
    .await;
    pms.check(1, 0, 98000);
}

#[tokio::test]
async fn direct_play_and_relay_use_the_same_session_as_the_timeline() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;
    let part = &playback.source.parts[0];

    let relay = playback
        .stream_headers(&Url::parse(&part.url).unwrap())
        .unwrap();

    send(&playback, &[(Started, 94), (Completed, 100)]).await;
    pms.check(1, 1, 100000);

    let session = pms.history.lock().reports[0].2.clone();

    assert!(!session.is_empty());
    assert!(
        pms.history
            .lock()
            .reports
            .iter()
            .all(|(_, _, id)| *id == session)
    );

    for headers in [&part.headers, &relay] {
        assert!(
            headers
                .iter()
                .any(|h| h.name == "X-Plex-Session-Identifier" && h.value == session)
        );
    }

    let next = pms.play().await;

    assert!(
        next.source.parts[0]
            .headers
            .iter()
            .any(|h| h.name == "X-Plex-Session-Identifier" && h.value != session)
    );
}

#[tokio::test]
async fn local_library_file_keeps_its_url_and_reports_the_matching_plex_episode() {
    use akaru_library::CandidateFormat;

    use crate::{
        Availability, Candidate, CatalogPlayback, EpisodeCard, EpisodeRef, TitleKey, TmdbKey,
        TmdbKind,
    };

    let pms = Pms::new(90).await;
    let title = TitleKey::Tmdb(TmdbKey {
        kind: TmdbKind::Tv,
        id: 420,
    });
    let root = pms.directory.path().join("media");
    let mut candidate = Candidate::new(title.clone(), "Northern Signal");

    candidate.format = CandidateFormat::Tv;
    candidate.season = Some(1);
    candidate.episode_count = Some(1);
    pms.app.replace_library_candidates(vec![candidate]);
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Northern Signal - 01.mkv"), []).unwrap();
    pms.app.add_library_root(root).await.unwrap();

    let file = pms
        .app
        .local_profile()
        .unwrap()
        .visible_files(Some(&title))
        .unwrap()
        .remove(0);
    let episode = EpisodeCard {
        title_key: title.clone(),
        reference: EpisodeRef::Main { number: 1 },
        season: None,
        title: "Fixture episode".into(),
        overview: String::new(),
        thumbnail: None,
        duration: None,
        availability: vec![
            Availability::ServerItem {
                server: pms.server.clone(),
                item: crate::ServerItemId::new("42"),
                version: None,
            },
            Availability::LocalFile(file.id),
        ],
    };
    let CatalogPlayback::Server(playback) = pms
        .app
        .prepare_catalog_playback(&episode, None, PlayOptions::default())
        .await
        .unwrap()
    else {
        panic!("missing Plex reporter")
    };

    assert!(playback.is_local_copy());
    assert!(playback.source.parts[0].url.starts_with("file://"));
    assert!(playback.source.parts[0].headers.is_empty());
    assert_eq!(playback.tracking().unwrap().identity().title, title);
    assert_eq!(playback.key(), &key(&pms.server, "42"));

    send(&playback, &[(Started, 1), (Completed, 100)]).await;
    pms.check(1, 0, 100000);
}

impl Pms {
    async fn download(&self) -> PlaybackSession {
        use akaru_downloads::{
            DownloadItemMetadata, DownloadMediaKind, EnqueueRequest, Payload, SourceKind,
        };

        use crate::{EpisodeRef, ServerBackend, ServerItemId};

        let title = key(&self.server, "42");
        let mut settings = self.app.download_settings();

        settings.custom_root = Some(self.directory.path().join("downloads"));
        settings.min_free_bytes = 0;
        self.app.set_download_settings(settings).unwrap();
        self.app
            .enqueue_download(EnqueueRequest {
                profile_id: self.app.active_profile().unwrap().id,
                global_key: "plex-server:42".into(),
                canonical_title: Some(title.clone()),
                canonical_episode: Some(EpisodeRef::Main { number: 1 }),
                source: SourceKind::MediaServer {
                    server_id: self.server.clone(),
                    backend: ServerBackend::Plex,
                    server_name: "Fixture".into(),
                },
                metadata: DownloadItemMetadata {
                    title: "Fixture episode".into(),
                    series_title: None,
                    media_kind: DownloadMediaKind::Episode,
                    season: Some(1),
                    episode: Some(1),
                    chapter: None,
                    year: None,
                    duration_ms: Some(100000),
                    server_id: Some(self.server.clone()),
                    server_item_id: Some(ServerItemId::new("42")),
                    library_id: None,
                    library_title: None,
                    media_source_id: None,
                    quality_label: None,
                },
                payload: Payload::InlineFile {
                    bytes: vec![1, 2, 3],
                    relative_path: "episode.mkv".into(),
                },
                attachments: Vec::new(),
            })
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while self.app.local_copy(&title, None).is_none() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        self.app.set_offline_mode(true).unwrap();

        let playback = self.play().await;

        assert!(playback.is_local_copy());
        playback
    }
}

#[tokio::test]
async fn offline_download_syncs_one_dated_stop_and_one_explicit_watch() {
    let pms = Pms::new(90).await;
    let playback = pms.download().await;

    send(
        &playback,
        &[
            (Started, 0),
            (Playing, 10),
            (Playing, 95),
            (Completed, 100),
            (Completed, 100),
        ],
    )
    .await;

    let ops = pms
        .app
        .downloads_engine()
        .pending_offline_ops(None)
        .unwrap();
    let recorded = ops.last().unwrap().occurred_at.unix_millis() / 1000;

    assert!(pms.history.lock().reports.is_empty());

    pms.app.set_offline_mode(false).unwrap();

    let sync = pms.app.sync_now().await.unwrap();

    assert_eq!(sync.failed_ops, 0);
    assert_eq!(pms.app.sync_now().await.unwrap().replayed_ops, 0);

    pms.check(1, 1, 100000);

    assert_eq!(pms.history.lock().offline, [(100000, recorded.to_string())]);
}

#[tokio::test]
async fn offline_resume_syncs_only_the_latest_position() {
    let pms = Pms::new(90).await;
    let playback = pms.download().await;

    send(&playback, &[(Started, 0), (Playing, 10), (Stopped, 38)]).await;
    pms.app.set_offline_mode(false).unwrap();

    let sync = pms.app.sync_now().await.unwrap();

    assert_eq!(sync.failed_ops, 0);

    pms.check(0, 0, 38000);

    let history = pms.history.lock();

    assert_eq!(history.offline.len(), 1);
    assert_eq!(history.reports.len(), 2);
    assert_eq!(history.reports[0].0, "playing");
    assert_eq!(history.reports[0].1, 38000);
    assert!(!history.reports[0].2.is_empty());
    assert_eq!(history.reports[0].2, history.reports[1].2);
}

#[tokio::test]
async fn offline_close_uses_the_threshold_cached_before_disconnect() {
    let pms = Pms::new(80).await;

    assert_eq!(pms.play().await.plex_watch_threshold(), Some(80));

    let playback = pms.download().await;

    assert_eq!(playback.plex_watch_threshold(), Some(80));

    send(&playback, &[(Started, 0), (Stopped, 83)]).await;
    pms.app.set_offline_mode(false).unwrap();
    pms.app.sync_now().await.unwrap();
    pms.check(1, 1, 100000);
}

#[tokio::test]
async fn retry_after_an_explicit_mark_fails_does_not_repeat_the_stop() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;

    send(&playback, &[(Started, 96)]).await;
    pms.history.lock().fail_mark = true;

    assert!(playback.report(Completed, progress(100)).await.is_err());

    send(&playback, &[(Completed, 100), (Completed, 100)]).await;
    pms.check(1, 1, 100000);
}

#[tokio::test]
async fn late_completion_after_a_partial_stop_marks_once_without_reopening_the_timeline() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;

    send(
        &playback,
        &[
            (Started, 1),
            (Stopped, 84),
            (Completed, 100),
            (Completed, 100),
        ],
    )
    .await;
    pms.check(1, 1, 84000);

    assert!(matches!(
        playback.report(Playing, progress(1)).await,
        Err(crate::MediaError::PlaybackStopped)
    ));
}

#[tokio::test]
async fn resuming_above_then_rewinding_gives_the_server_a_chance_to_mark_the_watch() {
    let pms = Pms::new(90).await;
    let playback = pms.play().await;

    send(&playback, &[(Started, 98), (Seeked, 30), (Completed, 100)]).await;
    pms.check(1, 0, 100000);
}

#[tokio::test]
async fn up_next_during_credits_finishes_even_before_the_server_threshold() {
    let pms = Pms::new(95).await;
    let playback = pms.play().await;

    send(&playback, &[(Started, 1), (Playing, 82), (Completed, 100)]).await;
    pms.check(1, 0, 100000);
}

#[tokio::test]
async fn autoplay_during_credits_finishes_an_above_threshold_resume_once() {
    let pms = Pms::new(80).await;
    let playback = pms.play().await;
    let mut countdown = BingeCountdown::default();
    let now = Instant::now();
    let seconds = Duration::from_secs;

    for (elapsed, expected) in [(0, NextAction::Countdown(10)), (10, NextAction::Advance)] {
        let action = countdown.update(
            now + seconds(elapsed),
            seconds(82 + elapsed),
            seconds(100),
            Some(seconds(82)),
            false,
            true,
        );

        assert_eq!(action, expected);

        if action == NextAction::Advance {
            send(&playback, &[(Completed, 100)]).await;
        } else {
            send(&playback, &[(Started, 82)]).await;
        }
    }

    pms.check(1, 1, 100000);
}

#[tokio::test]
async fn concurrent_sync_and_repeated_stop_do_not_replay_a_download_twice() {
    let pms = Pms::new(90).await;
    let playback = pms.download().await;

    send(&playback, &[(Started, 0), (Stopped, 92), (Stopped, 92)]).await;

    assert_eq!(pms.app.sync_now().await.unwrap().replayed_ops, 0);
    assert!(pms.history.lock().reports.is_empty());

    pms.app.set_offline_mode(false).unwrap();

    let (a, b) = tokio::join!(pms.app.sync_now(), pms.app.sync_now());

    assert_eq!(a.unwrap().replayed_ops + b.unwrap().replayed_ops, 1);

    pms.check(1, 1, 100000);
}

#[tokio::test]
async fn downloaded_playback_keeps_a_delivered_crossing_when_the_stop_fails() {
    let pms = Pms::new(90).await;
    let playback = pms.download().await;

    pms.app.set_offline_mode(false).unwrap();
    send(&playback, &[(Started, 5), (Seeked, 98)]).await;
    pms.history.lock().fail_next = true;
    send(&playback, &[(Completed, 100)]).await;
    pms.app.sync_now().await.unwrap();
    pms.check(1, 0, 100000);
}

#[tokio::test]
async fn offline_progress_is_superseded_when_online_reporting_recovers() {
    let pms = Pms::new(90).await;
    let playback = pms.download().await;

    send(&playback, &[(Started, 0), (Playing, 42)]).await;
    pms.app.set_offline_mode(false).unwrap();
    send(&playback, &[(Playing, 49), (Completed, 100)]).await;

    assert_eq!(pms.app.sync_now().await.unwrap().replayed_ops, 0);

    pms.check(1, 0, 100000);
}

#[tokio::test]
async fn connected_history_names_plex_after_the_server() {
    let pms = Pms::new(90).await;
    let summary = pms.app.servers().unwrap().remove(0);
    let rows = pms.app.connected_history().await.unwrap();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, format!("{} · Plex", summary.name));
    assert_eq!(rows[0].provider, HistoryProvider::Plex);
}
