use std::{
    net::SocketAddr,
    path::Path,
    sync::{Arc, atomic::Ordering},
};

use akaru_app::{App, LibraryId, MediaBrowserKind, MemorySecretStore, StartConfig};
use axum::Router;
use slint::{ComponentHandle, Model};
use tokio::{net::TcpListener, task::JoinHandle};

use super::states::{Server, respond, runs_alone, until};
use crate::{
    HomeData, LibrariesData, MusicData, Options, bind_session, navigation::Page, pages::notice,
    prepare_profile, router::Video, screenshot::setup, ui_runtime,
};

const UNREACHABLE: &str = "Couldn’t reach Screening Room. Check that it is running.";
const NEEDS_SERVER: &str = "Offline mode is on. This list needs your server.";

async fn listen(address: SocketAddr, server: &Server) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind(address).await.unwrap();
    let address = listener.local_addr().unwrap();
    let routes = Router::new().fallback(respond).with_state(server.clone());

    let serving = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });

    (address, serving)
}

async fn start(folder: &Path, secrets: &Arc<MemorySecretStore>) -> App {
    App::start(
        StartConfig {
            database_path: folder.join("app.redb"),
            synthetic_catalog: false,
        },
        secrets.clone(),
    )
    .await
    .unwrap()
}

#[test]
fn pages_fill_when_their_server_answers_and_ask_nothing_in_offline_mode() {
    if !runs_alone(
        "without_server::pages_fill_when_their_server_answers_and_ask_nothing_in_offline_mode",
    ) {
        return;
    }

    let runtime = ui_runtime().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::default());
    let server = Server::default();

    server.healthy.store(true, Ordering::SeqCst);

    let (app, address, library) = runtime.block_on(async {
        let (address, serving) = listen(([127, 0, 0, 1], 0).into(), &server).await;
        let app = start(folder.path(), &secrets).await;

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();

        let account = app
            .sign_in_with_password(
                MediaBrowserKind::Jellyfin,
                vec![format!("http://{address}")],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();
        let library = Page::Library {
            server: account.id,
            library: LibraryId::new("movies"),
        };

        app.shutdown().await;
        drop(app);
        serving.abort();

        let _ = serving.await;
        let app = start(folder.path(), &secrets).await;

        (Arc::new(app), address, library)
    });
    let options = Options::parse(std::iter::empty()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app.clone(), None).unwrap();
    let home = ui.global::<HomeData>();
    let libraries = ui.global::<LibrariesData>();
    let shows = |source: &str| {
        let tiles = libraries.get_tiles();

        tiles.row_count() > 0 && tiles.iter().all(|tile| tile.source == source)
    };
    let open = |page: Page| {
        session.router.open(page);
        until(&pump, "the next page", || !session.router.loading());
    };

    session.router.start(Page::Home);
    until(&pump, "Home without its server", || {
        !home.get_status().is_empty()
    });

    assert_eq!(home.get_status(), UNREACHABLE);

    let (_, _serving) = session.runtime.block_on(listen(address, &server));

    session.runtime.block_on(app.restore_servers()).unwrap();
    until(&pump, "Home to fill by itself", || {
        home.get_status().is_empty() && !session.router.loading()
    });
    open(Page::Libraries);

    assert!(shows("Screening Room"));

    app.set_offline_mode(true).unwrap();

    let asked = server.asked.load(Ordering::SeqCst);

    open(Page::Home);

    let reasons = home
        .get_rails()
        .iter()
        .filter(|rail| rail.empty == NEEDS_SERVER)
        .count();

    assert_eq!(reasons, 3);
    assert!(home.get_status().is_empty());

    open(Page::Libraries);

    assert!(shows("On this device"));

    open(Page::Music);

    assert_eq!(ui.global::<MusicData>().get_notice(), notice::offline());

    open(library.clone());

    assert_eq!(session.router.current(), Page::Music);
    assert_eq!(server.asked.load(Ordering::SeqCst), asked);

    app.set_offline_mode(false).unwrap();
    open(library.clone());

    assert_eq!(session.router.current(), library);
    assert!(server.asked.load(Ordering::SeqCst) > asked);

    session.router.leave();
}
