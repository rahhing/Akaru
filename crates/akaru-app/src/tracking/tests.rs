use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_anilist::{AniList, Availability, OperationOutcome, RefreshReason};
use akaru_core::{bridge::BUNDLE_FILE, diagnostics::LogConfig};
use akaru_ids::{CatalogId, Dataset, Entry, EntryKind, Index};
use akaru_library::{Candidate, CandidateFormat};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_store::Store;
use akaru_trackers::{ClientConfig, OAuthTokens, TrackerAccount, TrackerClient, WriteIntent};
use akaru_types::TvdbId;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    task::JoinHandle,
    time::{sleep, sleep_until, timeout},
};

use super::{Client, slot};
use crate::{
    AniListId, AniListKind, AniListPlaybackOutcome, AniListScope, AniListStatus, App,
    CatalogPlayback, EpisodeCard, EpisodeRef, HistoryProvider, MediaBrowserKind, MediaDuration,
    MediaError, MediaIds, MediaTarget, MemorySecretStore, PlayOptions, PlaybackEvent,
    PlaybackIdentity, PlaybackProgress, PlaybackSession, PlaybackSource, ScopeClosed, ServerItemId,
    StartConfig, StartupOptions, Timestamp, TitleKey, TrackerService, TrackingError,
    TrackingPlayback, TrackingProfile, media_tests::replay::Replay,
};

const SERIES: &str = "Fixture Anime";
const EPISODE: EpisodeRef = EpisodeRef::Main { number: 3 };
const WATCHED_AT: Timestamp = Timestamp::from_unix_millis(1_700_000_000_123);
const VIEWER: &str = include_str!("../../../akaru-anilist/tests/fixtures/viewer.json");
const COLLECTION: &str = include_str!("../../../akaru-anilist/tests/fixtures/collection.json");
const EMBY_SIGN_IN: &str = include_str!("../../../../fixtures/servers/emby/sign-in-events.json");
const BRIDGE: &[u8] = include_bytes!("../../../akaru-export/tests/fixtures/satra2-v14.json");

fn title() -> TitleKey {
    TitleKey::AniList(AniListId::new(1))
}

fn config(path: &Path) -> StartConfig {
    StartConfig {
        database_path: path.join("akaru.redb"),
        synthetic_catalog: false,
    }
}

fn mappings() -> Arc<Index> {
    Arc::new(
        Dataset::new(
            vec![Entry {
                ids: vec![CatalogId::AniList(1), CatalogId::TvdbSeries(42)],
                kind: EntryKind::Tv,
                tvdb_season: Some(1),
                ..Entry::default()
            }],
            Vec::new(),
        )
        .index(),
    )
}

async fn start(path: &Path) -> App {
    App::start_with_downloads(
        config(path),
        Arc::new(MemorySecretStore::default()),
        Some(path.join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap()
}

async fn manual_tracking(app: &App) -> Arc<TrackingProfile> {
    app.tracking.shutdown().await;

    let profile = app.scope.current_profile().unwrap();
    let tracking = Arc::new(app.tracking.profile_tracking(profile));

    *app.tracking.active.lock() = Some(tracking.clone());

    tracking
}

fn http() -> ScopedClient {
    ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        request_timeout: Duration::from_secs(3),
        ..ClientProfile::default()
    })
    .unwrap()
}

fn time(ms: u64) -> MediaDuration {
    MediaDuration::from_millis(ms)
}

fn progress(ms: u64) -> PlaybackProgress {
    PlaybackProgress {
        position: time(ms),
        duration: Some(time(100_000)),
        ..PlaybackProgress::default()
    }
}

struct AniListFixture {
    url: String,
    state: Arc<GraphQl>,
    task: JoinHandle<()>,
}

struct GraphQl {
    offline: AtomicBool,
    entry: Mutex<Value>,
    mutations: Mutex<Vec<Value>>,
}

impl AniListFixture {
    async fn start(progress: u32, status: &str, repeat: u32) -> Self {
        let collection: Value = serde_json::from_str(COLLECTION).unwrap();
        let mut entry = collection["data"]["MediaListCollection"]["lists"][0]["entries"][0].clone();

        entry["status"] = json!(status);
        entry["progress"] = json!(progress);
        entry["repeat"] = json!(repeat);
        entry["media"]["episodes"] = json!(3);

        let state = Arc::new(GraphQl {
            offline: AtomicBool::new(false),
            entry: Mutex::new(entry),
            mutations: Mutex::default(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new()
            .route("/", post(graphql))
            .with_state(state.clone());

        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        Self { url, state, task }
    }

    async fn sign_in(&self, tracking: &TrackingProfile) -> Arc<AniList> {
        let client = Arc::new(
            AniList::with_client(
                tracking.profile_id().clone(),
                tracking.store.clone(),
                tracking.secrets.clone(),
                self.url.clone(),
                http(),
            )
            .unwrap(),
        );

        *tracking.anilist.lock() = Some(client.clone());

        tracking
            .anilist_sign_in_with_pin("fixture.eyJleHAiOjQxMDI0NDQ4MDB9.signature")
            .await
            .unwrap();

        client
    }

    fn assert_mutation(&self, progress: u32, repeat: Option<u32>) {
        let mutations = self.state.mutations.lock();

        assert_eq!(mutations.len(), 1);
        assert_eq!(mutations[0]["mediaId"], json!(1));
        assert_eq!(mutations[0]["progress"], json!(progress));
        assert_eq!(mutations[0]["repeat"], json!(repeat));
    }
}

impl Drop for AniListFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn graphql(State(state): State<Arc<GraphQl>>, Json(request): Json<Value>) -> Response {
    if state.offline.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }

    let response: Value = match request["operationName"].as_str().unwrap_or_default() {
        "GetViewer" => serde_json::from_str(VIEWER).unwrap(),
        "Probe" => json!({"data":{"GenreCollection":["Action"],"MediaTagCollection":[]}}),
        "AnimeCollection" => json!({"data":{"MediaListCollection":{
            "hasNextChunk":false,"lists":[{"name":"Fixture List","isCustomList":false,
                "entries":[state.entry.lock().clone()]}]
        }}}),
        "MangaCollection" => json!({"data":{"MediaListCollection":{
            "hasNextChunk":false,"lists":[]
        }}}),
        "WatchRelationsById" => {
            let id = request["variables"]["id"].as_u64().unwrap();
            let template: Value = serde_json::from_str(include_str!(
                "../../../akaru-anilist/tests/fixtures/public-anime.json"
            ))
            .unwrap();
            let node = |id, format| {
                let mut node = template["data"]["Media"].clone();

                node["id"] = json!(id);
                node["episodes"] = json!(12);
                node["format"] = json!(format);
                node
            };

            let mut media = node(id, "TV");

            media["relations"] = if id == 20829 {
                json!({"edges":[
                    {"relationType":"SEQUEL","node":node(20993, "TV")},
                    {"relationType":"SEQUEL","node":node(999, "OVA")}
                ]})
            } else {
                json!({"edges":[]})
            };
            json!({"data":{"Media":media}})
        }
        "EntryByMedia" => json!({"data":{"MediaList":state.entry.lock().clone()}}),
        "UpdateMediaListEntryProgress" | "SaveMediaListEntry" => {
            let variables = &request["variables"];
            let mut entry = state.entry.lock();

            state.mutations.lock().push(variables.clone());

            for field in ["progress", "repeat", "status"] {
                if let Some(value) = variables.get(field) {
                    entry[field] = value.clone();
                }
            }

            json!({"data":{"SaveMediaListEntry":entry.clone()}})
        }
        operation => panic!("unexpected GraphQL operation: {operation}"),
    };

    Json(response).into_response()
}

fn media_server(events: &[(&str, u64)], starts: &[u64]) -> Replay {
    let sign_in: Vec<Value> = serde_json::from_str(EMBY_SIGN_IN).unwrap();
    let mut steps = sign_in[..2].to_vec();

    for (index, start) in starts.iter().enumerate() {
        steps.push(json!({
            "method":"GET", "path":"/emby/Users/viewer/Items/episode",
            "response":{"Id":"episode","Type":"Episode","Name":"Third Signal","SeriesId":"series",
                "ParentIndexNumber":1,"IndexNumber":3,"RunTimeTicks":1_000_000_000}
        }));

        if index == 0 {
            steps.push(json!({
                "method":"GET", "path":"/emby/Users/viewer/Items/series",
                "response":{"Id":"series","Type":"Series","Name":SERIES,"ProviderIds":{"Tvdb":"42"}}
            }));
        }

        steps.push(json!({
            "method":"POST", "path":"/emby/Items/episode/PlaybackInfo",
            "body":{"StartTimeTicks":start * 10_000},
            "response":{"PlaySessionId":"playback-session","MediaSources":[{
                "Id":"main","SupportsDirectPlay":true,"RunTimeTicks":1_000_000_000
            }]}
        }));

        if let Some((path, position)) = events.get(index) {
            steps.push(json!({
                "method":"POST", "path":format!("/emby/Sessions/Playing{path}"),
                "body":{"ItemId":"episode","PositionTicks":position * 10_000},"status":204
            }));
        }
    }

    Replay::start(&serde_json::to_string(&steps).unwrap())
}

async fn connect(app: &App, server: &Replay) -> TitleKey {
    app.set_tracking_index(mappings());

    let server = app
        .sign_in_with_password(
            MediaBrowserKind::Emby,
            vec![server.base.join("/emby").unwrap().into()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();

    TitleKey::Server {
        server: server.id,
        item: ServerItemId::new("episode"),
    }
}

async fn server_playback(app: &App, key: &TitleKey) -> PlaybackSession {
    let playback = app
        .prepare_playback(key.clone(), PlayOptions::default())
        .await
        .unwrap();
    let tracking = playback.tracking().unwrap();

    assert_eq!(tracking.identity().title, title());
    assert_eq!(tracking.identity().episode, EPISODE);

    playback
}

async fn scan_local_copy(app: &App, directory: &Path) -> EpisodeCard {
    let root = directory.join("media");
    let mut candidate = Candidate::new(title(), SERIES);

    candidate.format = CandidateFormat::Tv;
    candidate.season = Some(1);
    candidate.episode_count = Some(3);
    app.replace_library_candidates(vec![candidate]);

    fs::create_dir(&root).unwrap();
    fs::write(root.join(format!("{SERIES} - 03.mkv")), b"fixture file").unwrap();

    let (_, scan) = app.add_library_root(root).await.unwrap();
    let show = app.catalog_title(title()).await.unwrap();
    let episode = show
        .title
        .episodes
        .snapshot()
        .into_iter()
        .find(|episode| episode.reference == EPISODE)
        .unwrap();

    assert_eq!(scan.discovered, 1);

    episode
}

async fn local_playback(
    app: &App,
    episode: &EpisodeCard,
) -> (PathBuf, Box<PlaybackSource>, Arc<TrackingPlayback>) {
    let CatalogPlayback::Local {
        path,
        source,
        tracking: Some(tracking),
    } = app
        .prepare_catalog_playback(episode, None, PlayOptions::default())
        .await
        .unwrap()
    else {
        panic!("scanned local playback expected");
    };

    assert_eq!(tracking.identity().title, title());
    assert_eq!(tracking.identity().episode, EPISODE);

    (path, source, tracking)
}

async fn assert_applied(client: &AniList) {
    let report = client.maintain().await.unwrap();

    assert!(
        matches!(
            report.replay.operations.as_slice(),
            [OperationOutcome::Applied { .. }]
        ),
        "{:?}",
        report.replay
    );
    assert!(!report.replay.more_pending);
}

#[tokio::test]
async fn server_playback_sends_the_mapped_episode_progress_to_anilist() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let profile = app.tracking().unwrap();
    let anilist = AniListFixture::start(1, "CURRENT", 0).await;

    let client = anilist.sign_in(&profile).await;
    let list = profile
        .anilist_list(AniListScope::Account, AniListKind::Anime)
        .unwrap();
    let server = media_server(&[("/Stopped", 85_000)], &[0]);
    let key = connect(&app, &server).await;
    let playback = server_playback(&app, &key).await;

    playback
        .report(PlaybackEvent::Stopped, progress(85_000))
        .await
        .unwrap();

    assert_eq!(list.snapshot()[0].progress, 3);

    timeout(Duration::from_secs(5), async {
        while client
            .snapshot(AniListScope::Account, AniListKind::Anime)
            .unwrap()
            .pending_operations
            > 0
        {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    anilist.assert_mutation(3, None);

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn scanned_local_playback_sends_the_episode_progress_to_anilist() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let profile = manual_tracking(&app).await;
    let anilist = AniListFixture::start(1, "CURRENT", 0).await;

    let client = anilist.sign_in(&profile).await;
    let episode = scan_local_copy(&app, directory.path()).await;
    let (path, source, tracking) = local_playback(&app, &episode).await;

    assert!(path.is_file());
    assert!(source.parts[0].url.starts_with("file://"));
    assert_eq!(
        tracking
            .report(PlaybackEvent::Playing, progress(79_999))
            .unwrap(),
        Some(AniListPlaybackOutcome::WaitingForThreshold)
    );
    assert!(matches!(
        tracking
            .report(PlaybackEvent::Playing, progress(80_001))
            .unwrap(),
        Some(AniListPlaybackOutcome::Recorded { operation: Some(_) })
    ));

    assert_applied(&client).await;
    anilist.assert_mutation(3, None);

    app.shutdown().await;
}

#[tokio::test]
async fn offline_playback_replays_one_anilist_mutation_after_the_recovery_probe() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let profile = manual_tracking(&app).await;
    let anilist = AniListFixture::start(1, "CURRENT", 0).await;

    let client = anilist.sign_in(&profile).await;
    let episode = scan_local_copy(&app, directory.path()).await;
    let (_, _, tracking) = local_playback(&app, &episode).await;

    anilist.state.offline.store(true, Ordering::Relaxed);

    for _ in 0..4 {
        assert!(matches!(
            client.facets().await,
            Err(akaru_anilist::Error::Request(
                akaru_anilist::RequestError::Http { status: 503 }
            ))
        ));
    }

    let Availability::Unavailable { probe_at } = client.availability() else {
        panic!("AniList outage expected");
    };

    tracking
        .report(PlaybackEvent::Playing, progress(85_000))
        .unwrap();
    tracking
        .report(PlaybackEvent::Stopped, progress(85_000))
        .unwrap();

    let snapshot = || {
        client
            .snapshot(AniListScope::Account, AniListKind::Anime)
            .unwrap()
    };
    let blocked = client.maintain().await.unwrap();

    assert_eq!(snapshot().pending_operations, 1);
    assert_eq!(snapshot().entries[0].progress, 3);
    assert!(blocked.replay.more_pending);
    assert!(blocked.replay.operations.is_empty());
    assert!(anilist.state.mutations.lock().is_empty());

    anilist.state.offline.store(false, Ordering::Relaxed);
    sleep_until(probe_at).await;

    let resumed = client.maintain().await.unwrap();

    assert!(resumed.recovered);
    assert!(matches!(
        resumed.replay.operations.as_slice(),
        [OperationOutcome::Applied { .. }]
    ));
    assert_eq!(snapshot().pending_operations, 0);
    assert_eq!(snapshot().entries[0].progress, 3);
    assert!(
        client
            .maintain()
            .await
            .unwrap()
            .replay
            .operations
            .is_empty()
    );

    anilist.assert_mutation(3, None);

    app.shutdown().await;
}

#[tokio::test]
async fn confirming_a_completed_rewatch_increments_repeat_without_reducing_progress() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let profile = manual_tracking(&app).await;
    let anilist = AniListFixture::start(3, "COMPLETED", 2).await;

    let client = anilist.sign_in(&profile).await;

    client
        .refresh_if_due(AniListKind::Anime, RefreshReason::Launch)
        .await
        .unwrap();

    let episode = scan_local_copy(&app, directory.path()).await;
    let (_, _, declined) = local_playback(&app, &episode).await;
    let (_, _, confirmed) = local_playback(&app, &episode).await;
    let report = |run: &TrackingPlayback| {
        run.report(PlaybackEvent::Stopped, progress(100_000))
            .unwrap()
    };
    let snapshot = || {
        client
            .snapshot(AniListScope::Account, AniListKind::Anime)
            .unwrap()
    };

    assert_eq!(report(&declined), Some(AniListPlaybackOutcome::AskRewatch));
    assert!(declined.rewatch_pending());
    assert_eq!(declined.resolve_rewatch(false).unwrap(), None);
    assert!(!declined.rewatch_pending());
    assert_eq!(snapshot().pending_operations, 0);
    assert_eq!(snapshot().entries[0].repeat, 2);

    assert_eq!(report(&confirmed), Some(AniListPlaybackOutcome::AskRewatch));
    assert!(confirmed.rewatch_pending());
    assert!(matches!(
        confirmed.resolve_rewatch(true).unwrap(),
        Some(AniListPlaybackOutcome::Recorded { operation: Some(_) })
    ));
    assert_eq!(confirmed.resolve_rewatch(true).unwrap(), None);
    assert!(!confirmed.rewatch_pending());
    assert_eq!(snapshot().entries[0].progress, 3);
    assert_eq!(snapshot().entries[0].repeat, 3);
    assert_eq!(snapshot().pending_operations, 1);

    assert_applied(&client).await;

    let saved = &snapshot().entries[0];

    assert_eq!(saved.status, AniListStatus::Completed);
    assert_eq!(saved.progress, 3);
    assert_eq!(saved.repeat, 3);

    anilist.assert_mutation(3, Some(3));

    app.shutdown().await;
}

fn install_trakt(profile: &TrackingProfile, base: &url::Url) -> TrackerClient {
    let mut settings = profile.settings().unwrap();
    let mut config = ClientConfig::new(TrackerService::Trakt);
    let account = TrackerAccount::new(profile.profile_id().clone(), "primary");

    settings.trakt.client_id = "fixture-client".into();
    settings.trakt.playback_enabled = true;
    config.client_id.clone_from(&settings.trakt.client_id);
    config.api_base = base.to_string();

    let client = TrackerClient::new(config, account, http(), profile.secrets.clone()).unwrap();

    client
        .install_tokens(OAuthTokens::new("fixture-token".into(), None, None).unwrap())
        .unwrap();
    profile.set_settings(&settings).unwrap();
    profile.tracker_clients.lock()[slot(TrackerService::Trakt)] = Some(Client {
        settings: settings.trakt,
        client: client.clone(),
    });

    client
}

#[tokio::test]
async fn tracker_queue_keeps_the_playback_timestamp_across_reopen_and_replay() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let profile = manual_tracking(&app).await;
    let fake = Replay::start(
        &json!([{
            "method":"POST","path":"/sync/history",
            "body":{"shows":[{"ids":{"tvdb":42},"seasons":[{"number":1,"episodes":[{
                "number":3,"watched_at":"2023-11-14T22:13:20.123Z"
            }]}]}]},
            "response":{"added":{"episodes":1}}
        }])
        .to_string(),
    );

    let tracker = install_trakt(&profile, &fake.base);
    let mut identity = PlaybackIdentity::new(title(), EPISODE);

    identity.history = Some(MediaTarget::episode(
        MediaIds {
            tvdb: Some(TvdbId::new(42)),
            ..Default::default()
        },
        1,
        3,
    ));

    let run = app.track_playback(identity).unwrap();

    run.report_at(PlaybackEvent::Playing, progress(85_000), WATCHED_AT)
        .unwrap();
    run.report_at(PlaybackEvent::Stopped, progress(86_000), Timestamp::now())
        .unwrap();

    let pending = profile
        .queue
        .pending(tracker.account(), TrackerService::Trakt)
        .unwrap();

    assert!(matches!(pending.as_slice(), [write] if matches!(
        &write.intent, WriteIntent::History { entry, watched: true }
        if entry.watched_at == Some(WATCHED_AT)
    )));

    app.shutdown().await;
    drop(profile);
    drop(app);

    let reopened = start(directory.path()).await;
    let profile = manual_tracking(&reopened).await;
    let tracker = install_trakt(&profile, &fake.base);

    assert_eq!(
        profile
            .queue
            .pending(tracker.account(), TrackerService::Trakt)
            .unwrap()
            .len(),
        1
    );

    profile.tracker_cycle(TrackerService::Trakt).await.unwrap();

    assert!(
        profile
            .queue
            .pending(tracker.account(), TrackerService::Trakt)
            .unwrap()
            .is_empty()
    );

    reopened.shutdown().await;
    fake.finish();
}

#[tokio::test]
async fn resume_points_follow_the_same_episode_in_both_source_directions() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;

    let episode = scan_local_copy(&app, directory.path()).await;
    let server = media_server(&[("/Stopped", 28_000)], &[0, 44_000]);
    let key = connect(&app, &server).await;
    let remote = server_playback(&app, &key).await;

    remote
        .report(PlaybackEvent::Stopped, progress(28_000))
        .await
        .unwrap();

    assert!(matches!(
        remote
            .report(PlaybackEvent::Completed, progress(100_000))
            .await,
        Err(MediaError::PlaybackStopped)
    ));

    let (_, source, tracking) = local_playback(&app, &episode).await;

    assert_eq!(source.start_in_part, time(28_000));

    tracking
        .report(PlaybackEvent::Stopped, progress(44_000))
        .unwrap();

    assert_eq!(
        tracking
            .report(PlaybackEvent::Completed, progress(100_000))
            .unwrap(),
        None
    );

    let remote = server_playback(&app, &key).await;

    assert_eq!(remote.source.start_in_part, time(44_000));

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn startup_promotes_and_archives_the_bridge_once_and_reuses_diagnostics() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join(BUNDLE_FILE);
    let config = config(directory.path());

    let start = || {
        App::start_with(
            config.clone(),
            Arc::new(MemorySecretStore::default()),
            StartupOptions {
                data_directory: Some(directory.path().to_owned()),
                logging: Some(LogConfig::default()),
                ..StartupOptions::default()
            },
        )
    };

    fs::write(&source, BRIDGE).unwrap();

    let app = start().await.unwrap();
    let import = app.bridge_import().unwrap();
    let archive = import.archive.as_ref().unwrap();
    let profiles = app.list_profiles().await.unwrap();

    assert!(app.diagnostics().is_some());
    assert!(directory.path().join("logs/akaru.log").is_file());
    assert_eq!(import.report.source_schema, 14);
    assert_eq!(fs::read(archive).unwrap(), BRIDGE);
    assert!(!source.exists());
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].id.as_str(), "fixture-local");

    app.shutdown().await;
    drop(app);

    let app = start().await.unwrap();

    assert!(app.diagnostics().is_some());
    assert!(app.bridge_import().is_none());
    assert_eq!(app.list_profiles().await.unwrap(), profiles);
    assert_eq!(
        fs::read_dir(directory.path().join("bridge-archive"))
            .unwrap()
            .count(),
        1
    );

    app.shutdown().await;
}

#[tokio::test]
async fn a_live_playback_session_does_not_hold_the_database_after_shutdown() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let path = config(directory.path()).database_path;
    let server = media_server(&[("/Stopped", 28_000)], &[0]);

    let key = connect(&app, &server).await;
    let playback = server_playback(&app, &key).await;

    playback
        .report(PlaybackEvent::Stopped, progress(28_000))
        .await
        .unwrap();

    app.shutdown().await;
    drop(app);

    let reopened = Store::open(path).unwrap();

    assert!(matches!(
        playback.tracking().unwrap().resume(),
        Err(TrackingError::Closed(ScopeClosed))
    ));

    drop(reopened);
    server.finish();
}

#[tokio::test]
async fn plex_absolute_episode_24_updates_only_the_verified_second_cour() {
    check_plex_second_cour(false, true).await;
}

#[tokio::test]
async fn plex_absolute_episode_24_asks_before_updating_a_completed_second_cour() {
    check_plex_second_cour(true, true).await;
}

#[tokio::test]
async fn plex_absolute_episode_24_with_mismatched_guids_still_plays_without_list_changes() {
    check_plex_second_cour(false, false).await;
}

async fn check_plex_second_cour(rewatch: bool, matching_episode_id: bool) {
    use akaru_metadata::AniZipProvider;
    use akaru_servers::Endpoint;

    use crate::{SignInState, media::MediaOptions, server_anime::ServerAnime};

    let dir = tempfile::tempdir().unwrap();
    let record = |text| serde_json::from_str::<Vec<Value>>(text).unwrap();
    let parts = record(include_str!(
        "../../../../fixtures/servers/plex/playback.json"
    ));
    let mut transport = parts[1].clone();
    let episode_guid = if matching_episode_id {
        "tvdb://5452569"
    } else {
        "tvdb://8888888"
    };
    let episode = json!({"ratingKey":"42","grandparentRatingKey":"show","grandparentTitle":"Seraph of the End","parentIndex":1,"index":24,"type":"episode","title":"Episode 24","duration":100000,"Guid":[{"id":episode_guid}]});
    let show = json!({"ratingKey":"show","type":"show","title":"Seraph of the End","Guid":[{"id":"tvdb://289906"}]});

    transport["response"]["MediaContainer"]["Metadata"][0]
        .as_object_mut()
        .unwrap()
        .extend(episode.as_object().unwrap().clone());

    let row = |id, value| json!({"method":"GET","path":format!("/library/metadata/{id}"),"query":{"includeGuids":"1"},"response":{"MediaContainer":{"Metadata":[value]}}});
    let server = Replay::start(&serde_json::to_string(&[
        parts[0].clone(), json!({"method":"GET","path":"/","response":{"MediaContainer":{"machineIdentifier":"plex-server"}}}),
        json!({"method":"GET","path":"/hubs","response":{"MediaContainer":{"Hub":[{
            "hubIdentifier":"home.shows.recent","Metadata":[{"ratingKey":"show","type":"show","title":"Seraph of the End"}]
        }]}}}),
        row("42", episode),row("show", show),
        transport,parts[2].clone(),parts[3].clone(),
        json!({"method":"GET","path":"/:/prefs","response":{"MediaContainer":{"Setting":{"id":"LibraryVideoPlayedThreshold","value":90}}}}),
        json!({"method":"POST","path":"/:/timeline","query":{"state":"stopped"},"status":200}),
        json!({"method":"GET","path":"/:/scrobble","query":{"key":"42"},"status":200})
    ]).unwrap());
    let mut pin = record(include_str!(
        "../../../../fixtures/servers/plex/sign-in.json"
    ));

    pin[3]["response"][1]["connections"] =
        json!([{"uri":server.base.as_str(),"address":"127.0.0.1","local":true,"relay":false}]);

    let plex = Replay::start(&serde_json::to_string(&pin).unwrap());
    let endpoint = Endpoint::lan_http(plex.base.join("/api/v2").unwrap());

    let app = App::start_internal(
        config(dir.path()),
        Arc::new(MemorySecretStore::default()),
        MediaOptions {
            plex: Some((endpoint.clone(), endpoint, plex.base.join("/auth").unwrap())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let SignInState::PlexPin { id, .. } = app.start_plex_sign_in().await.unwrap() else {
        panic!("expected PIN");
    };

    let _ = app.poll_sign_in(id.clone()).await.unwrap();
    let SignInState::ChoosePlexServer { resources, .. } =
        app.poll_sign_in(id.clone()).await.unwrap()
    else {
        panic!("expected server");
    };
    let connected = app
        .select_plex_server(id, resources[0].id.clone(), true)
        .await
        .unwrap();
    let _home = app.server_home(Some(connected.id.clone())).await.unwrap();
    let show_key = TitleKey::Server {
        server: connected.id.clone(),
        item: ServerItemId::new("show"),
    };

    assert!(
        app.media_profile()
            .unwrap()
            .1
            .items
            .read()
            .get(&show_key)
            .is_some_and(|s| s.ids.tvdb.is_none())
    );

    let zip_part = |anime: u32, offset: u32| {
        let episodes = (1..=12_u32).map(|local| {
            let n = offset + local;
            (local.to_string(),json!({"tvdbId":if n==24 {5452569} else {5000000+n},"tvdbShowId":289906,"seasonNumber":1,"episodeNumber":n}))
        }).collect::<serde_json::Map<_,_>>();
        json!({"mappings":{"anilist_id":anime,"thetvdb_id":289906,"type":"TV"},"episodes":episodes})
    };
    let zip = Replay::start(&serde_json::to_string(&[
        json!({"method":"GET","path":"/mappings","query":{"thetvdb_id":"289906"},"response":zip_part(20829,0)}),
        json!({"method":"GET","path":"/mappings","query":{"anilist_id":"20993"},"response":zip_part(20993,12)})
    ]).unwrap());

    *app.tracking.server_anime.write() = Some(Arc::new(ServerAnime::new(
        AniZipProvider::new(http(), zip.base.to_string()),
        app.scope.store(),
    )));

    let profile = manual_tracking(&app).await;
    let fake = if rewatch {
        AniListFixture::start(12, "COMPLETED", 2).await
    } else {
        AniListFixture::start(11, "CURRENT", 0).await
    };

    {
        let mut entry = fake.state.entry.lock();

        entry["mediaId"] = json!(20993);
        entry["media"]["id"] = json!(20993);
        entry["media"]["episodes"] = json!(12);
    }

    let client = fake.sign_in(&profile).await;

    client
        .refresh_if_due(AniListKind::Anime, RefreshReason::Launch)
        .await
        .unwrap();

    let key = TitleKey::Server {
        server: connected.id,
        item: ServerItemId::new("42"),
    };
    let session = app
        .prepare_playback(
            key,
            PlayOptions {
                max_bitrate: Some(2_000_000),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let tracking = session.tracking().unwrap();

    assert_eq!(tracking.identity().episode, EpisodeRef::Main { number: 24 });

    session
        .report(PlaybackEvent::Completed, progress(100_000))
        .await
        .unwrap();
    if matching_episode_id {
        if rewatch {
            assert!(tracking.rewatch_pending());
            assert!(
                client
                    .maintain()
                    .await
                    .unwrap()
                    .replay
                    .operations
                    .is_empty()
            );
            assert!(fake.state.mutations.lock().is_empty());
            assert!(matches!(
                tracking.resolve_rewatch(true).unwrap(),
                Some(AniListPlaybackOutcome::Recorded { .. })
            ));
        }
        assert_applied(&client).await;

        let written = fake.state.mutations.lock().clone();

        assert_eq!(written.len(), 1);
        assert_eq!(written[0]["mediaId"], 20993);
        assert_eq!(written[0]["progress"], 12);
        assert_eq!(written[0]["status"], "COMPLETED");
        if rewatch {
            assert_eq!(written[0]["repeat"], 3);
        }
    } else {
        assert!(!tracking.rewatch_pending());
        assert!(
            client
                .maintain()
                .await
                .unwrap()
                .replay
                .operations
                .is_empty()
        );
        assert!(fake.state.mutations.lock().is_empty());
    }
    app.shutdown().await;
    zip.finish();
    plex.finish();
    server.finish();
}

#[tokio::test]
async fn connected_trackers_are_listed_by_name_in_the_shown_order() {
    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let profile = manual_tracking(&app).await;

    for service in [
        TrackerService::Mal,
        TrackerService::Trakt,
        TrackerService::Simkl,
        TrackerService::Mdblist,
    ] {
        let mut config = ClientConfig::new(service);
        let settings = profile.settings().unwrap().tracker(service).clone();
        let account = TrackerAccount::new(profile.profile_id().clone(), "primary");

        config.api_base = "http://127.0.0.1:9/".into();
        config.client_id = "fixture-client".into();
        config.simkl_v1_client_id = "fixture-client".into();

        let client = TrackerClient::new(config, account, http(), profile.secrets.clone()).unwrap();

        client
            .install_tokens(OAuthTokens::new("fixture-token".into(), None, None).unwrap())
            .unwrap();
        profile.tracker_clients.lock()[slot(service)] = Some(Client { settings, client });
    }

    let rows = app
        .connected_history()
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.name, row.provider))
        .collect::<Vec<_>>();

    assert_eq!(
        rows,
        [
            ("Trakt".to_owned(), HistoryProvider::Trakt),
            ("SIMKL".to_owned(), HistoryProvider::Simkl),
            ("MyAnimeList".to_owned(), HistoryProvider::Mal),
            ("MDBList".to_owned(), HistoryProvider::Mdblist),
        ]
    );

    app.shutdown().await;
}
