use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use akaru_app::SettingsTab;
use akaru_testkit::{Request, Response, Server};
use akaru_torrent::{AddTorrent, AddTorrentOptions, SessionOptions, TorrentSession};
use librqbit::{
    CreateTorrentOptions, ListenerMode, ListenerOptions, create_torrent,
    spawn_utils::BlockingSpawner,
};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};
use tokio::net::TcpListener;
use url::Url;

use super::{
    Live, PHONE, TABLET, runs_alone,
    theatre::{EPISODES, OPEN_CLIP, Theatre, make_clip},
    track::{Changes, connect_anilist, first_entry, list_answer},
};
use crate::{
    PageKind, SettingsData, StreamingData, VideoData, navigation::Page, stream::NEARBY_ALLOWED,
};

const ALONE: &str = "stream";
const TITLE: &str = "Fixture Anime";
const FILE: &str = "Fixture Anime - 01.mkv";
const KEY: &str = "made-up-key";

const STREAMS: &str = r#"
class Provider {
    getSettings() { return { episodeServers: ["Harbour"], supportsDub: false }; }
    search(options) { return [{ id: "fixture", title: options.media.romajiTitle, url: "PLACE", subOrDub: "sub" }]; }
    findEpisodes(id) { return [1, 2, 3, 4].map(number => ({ id: id + number, number, url: "PLACE", title: "Episode " + number })); }
    findEpisodeServer(episode, server) {
        return { server, headers: {}, videoSources: [{ url: "PLACE", type: "mp4", quality: "720p", subtitles: [] }] };
    }
}"#;

const RELEASES: &str = r#"
class Provider {
    getSettings() { return { canSmartSearch: true, smartSearchFilters: ["episodeNumber"], supportsAdult: false, type: "main" }; }
    release() {
        return {
            name: "[Harbour] Fixture Anime - 01 [720p].mkv", episodeNumber: 1, resolution: "720p",
            releaseGroup: "Harbour", seeders: 1, size: 25000000, formattedSize: "25 MB",
            infoHash: "HASH", magnetLink: "PLACE", isBestRelease: true, date: "2026-12-01"
        };
    }
    search() { return [this.release()]; }
    smartSearch(options) { return options.batch ? [] : [this.release()]; }
    getTorrentInfoHash() { return "HASH"; }
    getTorrentMagnetLink() { return "PLACE"; }
    getLatest() { return [this.release()]; }
}"#;

struct Swarm {
    hash: String,
    magnet: String,
    _seed: TorrentSession,
}

impl Swarm {
    async fn start(folder: PathBuf) -> Self {
        let shared = folder.join("seed");
        let clip = shared.join(FILE);
        let details = folder.join("clip.torrent");

        fs::create_dir_all(&shared).unwrap();
        make_clip(&clip);
        fs::remove_file(clip.with_extension("srt")).unwrap();

        let torrent = create_torrent(
            &clip,
            CreateTorrentOptions::default(),
            &BlockingSpawner::new(4),
        )
        .await
        .unwrap();

        fs::write(&details, torrent.as_bytes().unwrap()).unwrap();

        let seed = TorrentSession::start(
            shared,
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                ipv4_only: true,
                listen: Some(ListenerOptions {
                    listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                    mode: ListenerMode::TcpOnly,
                    ..ListenerOptions::default()
                }),
                ..SessionOptions::default()
            },
        )
        .await
        .unwrap();
        let added = seed
            .add(
                AddTorrent::from_local_filename(details.to_str().unwrap()).unwrap(),
                AddTorrentOptions {
                    overwrite: true,
                    ..AddTorrentOptions::default()
                },
            )
            .await
            .unwrap();

        seed.wait_until_complete(added).await.unwrap();

        let tracker = tracker(seed.listen_addr().unwrap().port()).await;
        let hash = torrent.info_hash().as_string();
        let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=clip&tr={tracker}");

        Self {
            hash,
            magnet,
            _seed: seed,
        }
    }
}

async fn tracker(peer: u16) -> String {
    let mut answer = b"d8:intervali60e5:peers6:\x7f\x00\x00\x01".to_vec();

    answer.extend(peer.to_be_bytes());
    answer.push(b'e');

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let place = format!("http://{}/announce", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(move || async move { answer });

    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    url::form_urlencoded::byte_serialize(place.as_bytes()).collect()
}

fn media() -> Value {
    json!({
        "id": 1, "idMal": 9, "type": "ANIME", "format": "TV", "status": "FINISHED",
        "title": {"romaji": TITLE, "english": TITLE, "native": null, "userPreferred": TITLE},
        "description": "A made-up series for a test.", "episodes": EPISODES.len(), "duration": 1,
        "chapters": null, "volumes": null, "genres": ["Drama"], "season": "WINTER",
        "seasonYear": 2026, "startDate": {"year": 2026, "month": 1, "day": 2},
        "endDate": {"year": 2026, "month": 3, "day": 2}, "weightedScore": 80, "popularity": 10,
        "isAdult": false, "isFavourite": false, "nextAiringEpisode": null, "coverImage": null,
        "bannerImage": null, "synonyms": [], "tags": [], "trailer": null,
        "relations": {"edges": []}, "studios": {"nodes": [], "edges": []}, "externalLinks": [],
        "streamingEpisodes": [], "siteUrl": null,
        "characters": {"edges": [], "nodes": []}, "staff": {"edges": [], "nodes": []},
        "recommendations": {"edges": [], "nodes": []},
        "stats": {"scoreDistribution": [], "statusDistribution": []}, "rankings": [],
    })
}

fn anilist_answer(request: &Request, entry: &mut Value, changes: &Changes) -> Response {
    match request.json()["operationName"].as_str().unwrap_or_default() {
        "BaseAnimeById" | "AnimeDetailsById" | "CompleteAnimeById" | "TitleInfoById"
        | "WatchRelationsById" => {
            Response::new(200, json!({"data": {"Media": media()}}).to_string())
        }
        _ => list_answer(request, entry, changes),
    }
}

fn extension(request: &Request, video: &str, swarm: (&str, &str)) -> Response {
    let manifest = |id: &str, name: &str, kind: &str| {
        json!({
            "id": id, "name": name, "version": "1.0.0", "language": "javascript",
            "type": kind, "payloadURI": format!("{id}.js"),
        })
        .to_string()
    };

    let body = match request.target.as_str() {
        "/streams.json" => manifest("streams", "Harbour Streams", "onlinestream-provider"),
        "/releases.json" => manifest("releases", "Harbour Releases", "anime-torrent-provider"),
        "/streams.js" => STREAMS.replace("PLACE", video),
        "/releases.js" => RELEASES.replace("HASH", swarm.0).replace("PLACE", swarm.1),
        _ => return Response::new(404, "{}"),
    };

    Response::new(200, body)
}

pub(super) fn add_extensions(live: &Live, shelf: &str, names: &[&str]) {
    let extensions = live.app.extensions().unwrap();

    extensions.allow_nearby_repositories().unwrap();
    live.session.runtime.block_on(async {
        for name in names {
            let place = format!("{shelf}{name}.json");
            let added = extensions.add_repository(&place, None).await.unwrap();
            let offer = extensions
                .snapshot()
                .unwrap()
                .marketplace
                .into_iter()
                .find(|entry| entry.repository == added.id)
                .unwrap();

            let consent = extensions
                .prepare_install(&added.id, &offer.id)
                .await
                .unwrap();

            extensions.approve(consent).unwrap();
        }
    });
}

fn debrid_answer(request: &Request, video: &str, chosen: &AtomicBool) -> Response {
    let path = request.target.split('?').next().unwrap();

    let found = match (request.method.as_str(), path) {
        ("GET", "/user") => json!({"type": "premium", "expiration": "2030-01-01T00:00:00.000Z"}),
        ("POST", "/torrents/addMagnet") => json!({"id": "TRANSFER", "uri": ""}),
        ("GET", "/torrents/info/TRANSFER") => {
            let ready = chosen.load(Ordering::Relaxed);

            json!({
                "id": "TRANSFER", "filename": FILE, "progress": if ready { 100 } else { 0 },
                "status": if ready { "downloaded" } else { "waiting_files_selection" },
                "files": [{"id": 1, "path": format!("/{FILE}"), "bytes": 25_000_000, "selected": u8::from(ready)}],
                "links": if ready { vec!["https://debrid.example/d/1"] } else { Vec::new() },
            })
        }
        ("POST", "/torrents/selectFiles/TRANSFER") => {
            chosen.store(true, Ordering::Relaxed);

            return Response::new(204, "");
        }
        ("POST", "/unrestrict/link") => json!({"id": "1", "download": video}),
        _ => return Response::new(404, "{}"),
    };

    Response::new(200, found.to_string())
}

fn plays_and_returns(live: &Live, picture: &str) {
    let video = live.ui.global::<VideoData>();

    live.until("the film", || {
        live.ui.get_page() == PageKind::Player && video.get_progress() > 0.02
    });
    live.wait(super::SHORT_MOVEMENT);
    live.take("live", picture);
    live.press_named("Back");
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
}

fn choose_from(live: &Live, tab: &str, index: i32) {
    let sources = live.ui.global::<StreamingData>();

    live.press_named(&live.containing("Choose source, "));
    live.until("the sources", || live.named(tab).is_some());
    live.wait(super::MOVEMENT);
    live.press_named(tab);
    live.until(tab, || {
        sources.get_tab() == index && !sources.get_busy() && sources.get_rows().row_count() > 0
    });
    live.wait(super::MOVEMENT);
    live.take("live", &format!("sources-{}", tab.to_lowercase()));
}

fn closes_beside_the_sheet(live: &Live) {
    let covered = live.lowest("Play");

    live.press_named(&live.containing("Choose source, "));
    live.until("the sources", || live.named("Close sources").is_some());
    live.rest();
    live.press(covered);
    live.until("the closed sheet", || live.named("Close sources").is_none());
    live.rest();

    assert_eq!(live.ui.get_page(), PageKind::Title);
}

fn plays_from_every_source(size: PhysicalSize) {
    let live = Live::new(size);
    let settings = live.ui.global::<SettingsData>();
    let folder = live.folder.path().to_path_buf();
    let theatre: Theatre = live.theatre();
    let video = format!("{}{OPEN_CLIP}", theatre.address);

    let (list, shelf, debrid, swarm) = live.session.runtime.block_on(async {
        let mut entry = first_entry();
        let changes = Changes::default();
        let swarm = Swarm::start(folder).await;
        let stream = video.clone();
        let file = video.clone();
        let torrent = (swarm.hash.clone(), swarm.magnet.clone());
        let chosen = Arc::new(AtomicBool::new(false));

        let list =
            Server::start(move |request| anilist_answer(request, &mut entry, &changes)).await;
        let shelf =
            Server::start(move |request| extension(request, &stream, (&torrent.0, &torrent.1)))
                .await;
        let debrid = Server::start(move |request| debrid_answer(request, &file, &chosen)).await;

        (list, shelf, debrid, swarm)
    });

    NEARBY_ALLOWED.store(true, Ordering::Relaxed);
    live.app.keep_debrid_at(Url::parse(&debrid.base).unwrap());
    live.app
        .tracking()
        .unwrap()
        .keep_anilist_at(list.base.clone())
        .unwrap();
    add_extensions(&live, &shelf.base, &["streams", "releases"]);

    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session
        .router
        .open(Page::Settings(SettingsTab::MediaSources));
    live.rest();
    live.open_named("Real-Debrid, Connect");
    live.until("the question for the key", || {
        settings.get_streaming_login()
    });
    live.write("API key", KEY);
    live.wait(super::MOVEMENT);
    live.take("live", "debrid-key");
    live.press(live.lowest("Connect"));
    live.until("the debrid account", || {
        live.app
            .has_debrid_key(akaru_app::DebridProvider::RealDebrid)
    });
    live.rest();
    live.take("live", "media-sources");

    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("My lists"));

    live.rest();
    live.press_named(TITLE);
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.take("live", "anilist-title");

    closes_beside_the_sheet(&live);

    choose_from(&live, "Online", 1);
    live.press_topmost("Play");
    plays_and_returns(&live, "online-player");

    choose_from(&live, "Torrent", 2);
    live.press_topmost("Play");
    plays_and_returns(&live, "torrent-player");

    choose_from(&live, "Debrid", 3);
    live.press_topmost("Add and play");
    plays_and_returns(&live, "debrid-player");

    assert!(!swarm.hash.is_empty());
}

#[test]
fn an_episode_plays_from_every_source_on_a_phone() {
    if runs_alone(ALONE, "an_episode_plays_from_every_source_on_a_phone") {
        plays_from_every_source(PHONE);
    }
}

#[test]
fn an_episode_plays_from_every_source_on_a_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_every_source_on_a_tablet") {
        plays_from_every_source(TABLET);
    }
}
