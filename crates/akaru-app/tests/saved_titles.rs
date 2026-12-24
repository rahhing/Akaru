use std::{fs, net::SocketAddr, path::Path, sync::Arc, time::Duration};

use akaru_app::{
    ActionError, ActionOutcome, App, Availability, CatalogError, CatalogPlayback, ConnectionStatus,
    DomainEvent, DownloadMediaKind, DownloadState, EnqueueOutcome, EpisodeCard, EpisodeRef,
    MediaAction, MediaBrowserKind, MediaDuration, MediaError, PlayOptions, PlaybackEvent,
    PlaybackProgress, PlaybackSession, ServerError, ServerSeason, ServerTitleView, SpecialCode,
    StartConfig, TitleKey, TitleKind, TmdbKey, TmdbKind,
};
use akaru_net::AddressPolicy;
use akaru_secrets::MemorySecretStore;
use akaru_types::{ServerId, ServerItemId};
use axum::{
    Router,
    extract::{Path as AxumPath, Request},
    http::{StatusCode, Uri},
    middleware::{Next, from_fn},
    response::{IntoResponse, Json},
    routing::{get, post},
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tokio::{net::TcpListener, task::JoinHandle, time::timeout};
use url::{Url, form_urlencoded};

const EPISODES: [(u32, u32); 5] = [(0, 1), (1, 1), (1, 2), (2, 1), (2, 2)];

fn show() -> Value {
    json!({
        "Id": "show",
        "Name": "Lanterns",
        "Type": "Series",
        "ProviderIds": { "Tmdb": "4711" },
        "ImageTags": { "Primary": "tall" },
        "BackdropImageTags": ["wide"]
    })
}

fn film() -> Value {
    json!({
        "Id": "film",
        "Name": "Low Tide",
        "Type": "Movie",
        "ProductionYear": 2021,
        "ProviderIds": { "Tmdb": "12" },
        "ImageTags": { "Primary": "tall" },
        "BackdropImageTags": ["wide"],
        "RunTimeTicks": 1_200_000_000_u64,
        "UserData": { "Played": false, "PlaybackPositionTicks": 0 }
    })
}

fn season(number: u32) -> Value {
    json!({
        "Id": format!("s{number}"),
        "Name": if number == 0 { "Specials".to_owned() } else { format!("Season {number}") },
        "Type": "Season",
        "IndexNumber": number,
        "SeriesId": "show",
        "SeriesName": "Lanterns"
    })
}

fn episode((season, number): (u32, u32)) -> Value {
    json!({
        "Id": format!("s{season}e{number}"),
        "Name": format!("Part {number} of {season}"),
        "Type": "Episode",
        "SeriesId": "show",
        "SeriesName": "Lanterns",
        "SeasonId": format!("s{season}"),
        "ParentIndexNumber": season,
        "IndexNumber": number,
        "ImageTags": { "Primary": "still" },
        "RunTimeTicks": 1_200_000_000_u64,
        "UserData": { "Played": false, "PlaybackPositionTicks": 0 }
    })
}

fn items(rows: Vec<Value>) -> Json<Value> {
    Json(json!({ "TotalRecordCount": rows.len(), "Items": rows }))
}

fn router(asked: Arc<Mutex<Vec<String>>>) -> Router {
    Router::new()
        .route(
            "/System/Info/Public",
            get(|| async {
                Json(json!({
                    "Id": "home",
                    "ServerName": "Home",
                    "Version": "10.10.0",
                    "ProductName": "Jellyfin Server"
                }))
            }),
        )
        .route(
            "/Users/AuthenticateByName",
            post(|| async {
                Json(json!({
                    "AccessToken": "token",
                    "User": { "Id": "user-1", "Name": "tester" }
                }))
            }),
        )
        .route(
            "/Users/Me",
            get(|| async { Json(json!({ "Id": "user-1" })) }),
        )
        .route(
            "/Users/user-1/Items/{id}",
            get(|AxumPath(id): AxumPath<String>| async move {
                let row = match id.as_str() {
                    "show" => Some(show()),
                    "film" => Some(film()),
                    "s0" | "s1" | "s2" => id[1..].parse().ok().map(season),
                    _ => EPISODES
                        .into_iter()
                        .map(episode)
                        .find(|row| row["Id"] == id.as_str()),
                };

                row.map_or_else(
                    || StatusCode::NOT_FOUND.into_response(),
                    |row| Json(row).into_response(),
                )
            }),
        )
        .route(
            "/Shows/{id}/Seasons",
            get(|AxumPath(id): AxumPath<String>| async move {
                items(if id == "show" {
                    (0..=2).map(season).collect()
                } else {
                    Vec::new()
                })
            }),
        )
        .route(
            "/Items",
            get(|uri: Uri| async move {
                let query = uri.query().unwrap_or_default();
                let parent = form_urlencoded::parse(query.as_bytes())
                    .find_map(|(name, value)| (name == "ParentId").then_some(value));

                items(
                    EPISODES
                        .into_iter()
                        .map(episode)
                        .filter(|row| parent.as_deref() == row["SeasonId"].as_str())
                        .collect(),
                )
            }),
        )
        .route(
            "/Items/{id}/PlaybackInfo",
            post(|| async {
                Json(json!({
                    "PlaySessionId": "session",
                    "MediaSources": [{
                        "Id": "source",
                        "Name": "1080p",
                        "Container": "mkv",
                        "RunTimeTicks": 1_200_000_000_u64,
                        "SupportsDirectPlay": true,
                        "MediaStreams": [{ "Type": "Video", "Width": 1920, "Height": 1080 }]
                    }]
                }))
            }),
        )
        .route(
            "/Videos/{id}/stream",
            get(|AxumPath(id): AxumPath<String>| async move { id }),
        )
        .route(
            "/Items/{id}/Images/Primary",
            get(|AxumPath(id): AxumPath<String>| async move { format!("{id} upright") }),
        )
        .route(
            "/Items/{id}/Images/Backdrop/0",
            get(|AxumPath(id): AxumPath<String>| async move { format!("{id} wide") }),
        )
        .layer(from_fn(move |request: Request, next: Next| {
            asked.lock().push(request.uri().path().to_owned());
            next.run(request)
        }))
}

struct Home {
    directory: TempDir,
    secrets: Arc<MemorySecretStore>,
    asked: Arc<Mutex<Vec<String>>>,
    address: SocketAddr,
    serving: JoinHandle<()>,
}

impl Home {
    async fn new() -> Self {
        let asked = Arc::default();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let serving = serve(listener, &asked);

        Self {
            directory: tempdir().unwrap(),
            secrets: Arc::default(),
            asked,
            address,
            serving,
        }
    }

    async fn open(&self) -> App {
        App::start_with_downloads(
            StartConfig {
                database_path: self.directory.path().join("app.redb"),
                synthetic_catalog: false,
            },
            self.secrets.clone(),
            Some(self.directory.path().join("downloads")),
            AddressPolicy::AllowPrivate,
        )
        .await
        .unwrap()
    }

    async fn sign_in(&self) -> App {
        let app = self.open().await;

        app.sign_in_with_password(
            MediaBrowserKind::Jellyfin,
            vec![format!("http://{}", self.address)],
            "tester".to_owned(),
            "secret".to_owned(),
            true,
        )
        .await
        .unwrap();

        app
    }

    async fn stop_serving(&mut self) {
        self.serving.abort();

        let _ = (&mut self.serving).await;
    }

    async fn serve_again(&mut self) {
        let listener = TcpListener::bind(self.address).await.unwrap();

        self.serving = serve(listener, &self.asked);
    }

    async fn save_everything_and_close(&self) {
        let app = self.sign_in().await;

        save_everything(&app).await;
        close(app).await;
    }
}

async fn close(app: App) {
    app.shutdown().await;
}

fn serve(listener: TcpListener, asked: &Arc<Mutex<Vec<String>>>) -> JoinHandle<()> {
    let router = router(asked.clone());

    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() })
}

fn server_key(item: &str) -> TitleKey {
    TitleKey::Server {
        server: ServerId::new("home"),
        item: ServerItemId::new(item),
    }
}

async fn wait_saved(app: &App, count: usize) {
    timeout(Duration::from_secs(10), async {
        while app
            .downloads()
            .unwrap()
            .iter()
            .filter(|job| job.state == DownloadState::Completed)
            .count()
            < count
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

fn item_id(episode: &EpisodeCard) -> String {
    episode
        .availability
        .iter()
        .find_map(|source| match source {
            Availability::ServerItem { item, .. } => Some(item.to_string()),
            _ => None,
        })
        .unwrap()
}

fn lanterns() -> TitleKey {
    TitleKey::Tmdb(TmdbKey {
        kind: TmdbKind::Tv,
        id: 4711,
    })
}

fn picture(address: Option<&str>) -> String {
    let path = Url::parse(address.unwrap())
        .unwrap()
        .to_file_path()
        .unwrap();

    fs::read_to_string(path).unwrap()
}

fn all_episodes(view: &ServerTitleView) -> Vec<EpisodeCard> {
    view.seasons
        .snapshot()
        .iter()
        .flat_map(|season| season.episodes.snapshot())
        .collect()
}

fn is_saved(app: &App, episode: &EpisodeCard) -> bool {
    app.episode_copies(episode)
        .iter()
        .any(|copy| copy.name == "This device")
}

async fn play(app: &App, episode: &EpisodeCard) -> PlaybackSession {
    let CatalogPlayback::Server(session) = app
        .prepare_catalog_playback(episode, None, PlayOptions::default())
        .await
        .unwrap()
    else {
        panic!("a saved episode plays through its session");
    };

    *session
}

fn played_file(session: &PlaybackSession) -> String {
    let path = Url::parse(&session.source.parts[0].url)
        .unwrap()
        .to_file_path()
        .unwrap();

    fs::read_to_string(path).unwrap()
}

async fn stop_at(session: &PlaybackSession, position: MediaDuration) {
    session
        .report(
            PlaybackEvent::Paused,
            PlaybackProgress {
                position,
                duration: Some(MediaDuration::from_millis(120_000)),
                audio_stream: None,
                subtitle_stream: None,
            },
        )
        .await
        .unwrap();
}

fn season_items(season: &ServerSeason) -> Vec<String> {
    season.episodes.snapshot().iter().map(item_id).collect()
}

async fn save_everything(app: &App) {
    let mut outcomes = app.download_title(server_key("show")).await.unwrap();

    outcomes.extend(app.download_title(server_key("film")).await.unwrap());

    assert_eq!(outcomes.len(), EPISODES.len() + 1);
    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome, EnqueueOutcome::Enqueued(_)))
    );

    wait_saved(app, EPISODES.len() + 1).await;
}

fn were_known(outcomes: &[EnqueueOutcome]) -> bool {
    !outcomes.is_empty()
        && outcomes
            .iter()
            .all(|outcome| matches!(outcome, EnqueueOutcome::Deduplicated { .. }))
}

fn assert_inside(path: &Path, directory: &Path) {
    assert!(path.starts_with(directory), "{path:?} is in {directory:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_season_is_saved_marked_and_played_as_its_own() {
    let home = Home::new().await;
    let app = home.sign_in().await;

    save_everything(&app).await;

    let view = app.catalog_title(server_key("show")).await.unwrap();
    let seasons = view.seasons.snapshot();

    assert_eq!(
        seasons.iter().map(season_items).collect::<Vec<_>>(),
        [vec!["s0e1"], vec!["s1e1", "s1e2"], vec!["s2e1", "s2e2"]]
    );

    home.asked.lock().clear();

    for episode in seasons.iter().flat_map(|season| season.episodes.snapshot()) {
        let session = play(&app, &episode).await;

        assert!(session.is_local_copy());
        assert_eq!(played_file(&session), item_id(&episode));
    }

    assert!(
        !home
            .asked
            .lock()
            .iter()
            .any(|path| path.ends_with("PlaybackInfo"))
    );

    app.remove_download("home:s2e1").unwrap();

    let first = seasons[1].episodes.snapshot()[0].clone();
    let second = seasons[2].episodes.snapshot()[0].clone();

    assert_eq!(first.reference, second.reference);
    assert!(is_saved(&app, &first));
    assert!(!is_saved(&app, &second));

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_episode_keeps_the_identity_of_its_stream() {
    let home = Home::new().await;
    let app = home.sign_in().await;

    save_everything(&app).await;

    let jobs = app.downloads().unwrap();
    let stored = |item: &str| {
        let job = jobs
            .iter()
            .find(|job| job.global_key == format!("home:{item}"))
            .unwrap();

        assert_inside(
            &app.local_copy_by_key(&job.global_key).unwrap().primary_path,
            home.directory.path(),
        );

        (job.canonical_title.clone(), job.canonical_episode.clone())
    };
    let show = Some(lanterns());

    assert_eq!(
        stored("s1e2"),
        (show.clone(), Some(EpisodeRef::Main { number: 2 }))
    );
    assert_eq!(
        stored("s2e2"),
        (
            show,
            Some(EpisodeRef::Special {
                code: SpecialCode::new("S02E02")
            })
        )
    );

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_copy_and_its_stream_share_their_place() {
    let home = Home::new().await;
    let app = home.sign_in().await;
    let place = MediaDuration::from_millis(45_000);

    save_everything(&app).await;

    let view = app.catalog_title(server_key("show")).await.unwrap();
    let seasons = view.seasons.snapshot();
    let first = seasons[1].episodes.snapshot()[1].clone();
    let second = seasons[2].episodes.snapshot()[1].clone();

    stop_at(&play(&app, &second).await, place).await;

    for item in ["home:s1e2", "home:s2e2"] {
        app.remove_download(item).unwrap();
    }

    let streamed = play(&app, &second).await;
    let untouched = play(&app, &first).await;

    assert!(!streamed.is_local_copy());
    assert_eq!(streamed.source.start_in_part, place);
    assert!(!untouched.is_local_copy());
    assert_eq!(untouched.source.start_in_part, MediaDuration::default());

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_show_opens_and_plays_without_its_server() {
    let mut home = Home::new().await;
    let place = MediaDuration::from_millis(45_000);
    let app = home.sign_in().await;

    save_everything(&app).await;

    let view = app.catalog_title(server_key("show")).await.unwrap();

    stop_at(&play(&app, &all_episodes(&view)[4]).await, place).await;
    close(app).await;
    home.stop_serving().await;

    let app = home.open().await;

    for requested in [server_key("s2e1"), lanterns()] {
        let view = app.catalog_title(requested).await.unwrap();
        let card = &view.title.card;
        let seasons = view.seasons.snapshot();
        let episodes = all_episodes(&view);

        assert_eq!((&card.key, card.title.as_str()), (&lanterns(), "Lanterns"));
        assert_eq!(picture(card.artwork.poster.as_deref()), "show upright");
        assert_eq!(picture(card.artwork.backdrop.as_deref()), "show wide");
        assert_eq!(
            seasons
                .iter()
                .map(|season| (season.name.as_str(), season_items(season)))
                .collect::<Vec<_>>(),
            [
                ("Specials", vec!["s0e1".to_owned()]),
                ("Season 1", vec!["s1e1".to_owned(), "s1e2".to_owned()]),
                ("Season 2", vec!["s2e1".to_owned(), "s2e2".to_owned()]),
            ]
        );

        for episode in &episodes {
            let copies = app.episode_copies(episode);
            let session = play(&app, episode).await;

            assert_eq!(copies.len(), 1);
            assert_eq!(copies[0].name, "This device");
            assert_eq!(played_file(&session), item_id(episode));
            assert_eq!(
                picture(episode.thumbnail.as_deref()),
                format!("{} upright", item_id(episode))
            );
        }

        assert_eq!(play(&app, &episodes[4]).await.source.start_in_part, place);
        assert_eq!(
            play(&app, &episodes[2]).await.source.start_in_part,
            MediaDuration::default()
        );
    }

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_already_saved_is_not_asked_for_again() {
    let mut home = Home::new().await;

    let app = home.sign_in().await;

    save_everything(&app).await;
    home.asked.lock().clear();

    let show = app.download_title(server_key("show")).await.unwrap();
    let film = app.download_title(server_key("film")).await.unwrap();
    let pressed = app
        .perform(MediaAction::Download {
            key: server_key("show"),
        })
        .await
        .unwrap();

    assert_eq!((show.len(), film.len()), (EPISODES.len(), 1));
    assert!(were_known(&show) && were_known(&film));
    assert_eq!(
        pressed,
        ActionOutcome::DownloadQueued {
            key: server_key("show"),
            added: 0,
        }
    );
    assert!(
        !home
            .asked
            .lock()
            .iter()
            .any(|path| path.ends_with("PlaybackInfo"))
    );

    close(app).await;
    home.stop_serving().await;

    let app = home.open().await;
    let view = app.catalog_title(server_key("s2e1")).await.unwrap();

    for season in view.seasons.snapshot() {
        assert!(were_known(&app.download_season(&season).await.unwrap()));
    }

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_movie_opens_and_plays_without_its_server() {
    let mut home = Home::new().await;

    home.save_everything_and_close().await;
    home.stop_serving().await;

    let app = home.open().await;
    let view = app.catalog_title(server_key("film")).await.unwrap();
    let card = &view.title.card;
    let episodes = view.title.episodes.snapshot();

    let session = play(&app, &episodes[0]).await;

    assert_eq!((card.title.as_str(), card.year), ("Low Tide", 2021));
    assert_eq!(card.kind, TitleKind::Movie);
    assert_eq!(picture(card.artwork.poster.as_deref()), "film upright");
    assert!(view.seasons.snapshot().is_empty());
    assert_eq!(episodes.len(), 1);
    assert_eq!(played_file(&session), "film");

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_title_that_is_not_saved_says_why_it_does_not_open_or_play() {
    let mut home = Home::new().await;

    let app = home.sign_in().await;

    let view = app.catalog_title(server_key("show")).await.unwrap();
    let episode = all_episodes(&view)[0].clone();
    let failure = async |app: &App| {
        app.prepare_catalog_playback(&episode, None, PlayOptions::default())
            .await
            .err()
    };
    let refusal = async |app: &App| app.catalog_title(server_key("show")).await.err();

    app.set_offline_mode(true).unwrap();

    for error in [refusal(&app).await, failure(&app).await] {
        assert!(matches!(
            error,
            Some(CatalogError::Media(MediaError::Server(
                ServerError::Offline
            )))
        ));
    }

    app.set_offline_mode(false).unwrap();
    close(app).await;
    home.stop_serving().await;

    let app = home.open().await;

    for error in [refusal(&app).await, failure(&app).await] {
        assert!(matches!(
            error,
            Some(CatalogError::Media(MediaError::Server(
                ServerError::Connect
            )))
        ));
    }

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_mode_asks_no_server_until_it_is_turned_off() {
    let home = Home::new().await;
    let app = home.sign_in().await;

    save_everything(&app).await;

    let use_everything = async |app: &App| {
        let view = app.catalog_title(server_key("s1e1")).await.unwrap();

        for episode in all_episodes(&view) {
            assert_eq!(played_file(&play(app, &episode).await), item_id(&episode));
        }

        assert!(app.server_home(None).await.is_ok());
        assert!(app.server_libraries(ServerId::new("home")).await.is_err());
    };

    app.set_offline_mode(true).unwrap();
    home.asked.lock().clear();

    use_everything(&app).await;

    let refused = app
        .perform(MediaAction::Download {
            key: server_key("show"),
        })
        .await;

    assert!(matches!(
        refused,
        Err(ActionError::Media(MediaError::Server(ServerError::Offline)))
    ));

    close(app).await;

    let app = home.open().await;

    use_everything(&app).await;

    let servers = app.restore_servers().await.unwrap();
    let mut events = app.subscribe_events();

    assert_eq!(servers[0].status, ConnectionStatus::Offline);
    assert_eq!(*home.asked.lock(), Vec::<String>::new());

    app.set_offline_mode(false).unwrap();

    let connected = timeout(Duration::from_secs(5), async {
        loop {
            if let DomainEvent::ServerConnected { server } = events.recv().await.unwrap() {
                return server;
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(connected, ServerId::new("home"));
    assert!(app.catalog_title(server_key("show")).await.is_ok());

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_was_off_at_the_start_is_tried_again() {
    let mut home = Home::new().await;

    close(home.sign_in().await).await;
    home.stop_serving().await;

    let app = home.open().await;
    let status = async || app.restore_servers().await.unwrap()[0].status;

    assert_eq!(status().await, ConnectionStatus::Offline);

    home.serve_again().await;

    assert_eq!(status().await, ConnectionStatus::Online);
    assert!(app.catalog_title(server_key("show")).await.is_ok());

    close(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_pictures_of_a_show_stay_until_its_last_episode_is_removed() {
    let home = Home::new().await;
    let app = home.sign_in().await;
    let show = home.directory.path().join("downloads/Shows/Lanterns");

    save_everything(&app).await;

    for job in app.downloads().unwrap() {
        let poster = if job.metadata.media_kind == DownloadMediaKind::Movie {
            "film upright"
        } else {
            "show upright"
        };

        assert_eq!(picture(app.saved_poster(&job).as_deref()), poster);
    }

    for (season, number) in EPISODES {
        assert!(show.join("poster.jpg").is_file());
        assert!(show.join("backdrop.jpg").is_file());

        app.remove_download(&format!("home:s{season}e{number}"))
            .unwrap();
    }

    assert!(!show.exists());

    close(app).await;
}
