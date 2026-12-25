use std::{
    io::Cursor,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use akaru_app::{
    App, LibraryId, MediaBrowserKind, MemorySecretStore, MusicKind, PlayOptions, ServerItemId,
    StartConfig, TitleKey,
};
use akaru_testkit::Replay;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use parking_lot::Mutex;
use serde_json::{Value, json};
use slint::Model;
use tokio::net::TcpListener;

use super::*;
use crate::{
    HomeData, LibrariesData, MusicControl, MusicData, PageKind, SignInData, SignInStep, TitleData,
    bind_session, navigation::PlayRequest, prepare_profile, stream::StreamRelay, ui_runtime,
};

const AUTH: &str = include_str!("../../../fixtures/servers/jellyfin/sign-in.json");
const EMBY_PLAYBACK: &str = include_str!("../../../fixtures/servers/emby/playback-lookup.json");
const TOKEN: &str = "test-token";
const TITLE: &str = "Signal Over the Sound";
const LIBRARY: &str = "Screening Room";
const CLIP_SECONDS: u64 = 20;
const WAIT: Duration = Duration::from_secs(12);

type Reports = Arc<Mutex<Vec<(String, Value)>>>;

#[derive(Clone)]
struct Fixture {
    auth: Arc<Vec<Value>>,
    playback: Value,
    films: Arc<Vec<Value>>,
    clip: axum::body::Bytes,
    art: Arc<Vec<axum::body::Bytes>>,
    foreign: String,
    redirect_away: Arc<AtomicBool>,
    media_requested: Arc<AtomicBool>,
    trailer_requested: Arc<AtomicBool>,
    trailer_playback_info: Arc<AtomicBool>,
    retry_requested: Arc<AtomicBool>,
    reports: Reports,
    asked: Arc<Mutex<Vec<String>>>,
    refusals: Arc<AtomicUsize>,
}

fn films() -> Vec<Value> {
    [
        TITLE,
        "Blue Hour",
        "Glass Harbor",
        "The Long Crossing",
        "A City of Islands",
        "Night Transit",
        "The Quiet Current",
        "Northbound",
        "Low Water",
        "Windward",
        "The Field Station",
        "Across the Inlet",
    ]
    .into_iter()
    .enumerate()
    .map(|(index, title)| {
        let id = if index == 0 { "movie".to_owned() } else { format!("film-{index}") };

        json!({
            "Id": id, "Name": title, "Type": "Movie", "ProductionYear": 2024 + index % 3,
            "Overview": "A radio operator on a remote island picks up a signal that changes what she knows about the coast, and the people waiting on the other side.",
            "RunTimeTicks": CLIP_SECONDS * 10_000_000,
            "ImageTags": {"Primary":"poster"}, "BackdropImageTags":["backdrop"],
            "Genres": ["Drama", "Mystery"],
            "UserData": {"PlaybackPositionTicks": if index == 0 { 20_000_000 } else { 0 }},
        })
    })
    .collect()
}

fn episode(id: &str, title: &str, number: u32) -> Value {
    json!({
        "Id": id, "Name": title, "Type": "Episode",
        "ParentId": "season", "SeriesId": "series", "SeriesName": "Fixture Series",
        "ParentIndexNumber": 1, "IndexNumber": number,
        "RunTimeTicks": CLIP_SECONDS * 10_000_000,
        "ImageTags": {"Primary":"poster"},
    })
}

fn gallery() -> Vec<axum::body::Bytes> {
    let palettes = [
        ([26u8, 63, 91], [236u8, 149, 85]),
        ([28, 44, 80], [95, 173, 206]),
        ([29, 86, 85], [240, 216, 144]),
        ([87, 38, 43], [241, 161, 98]),
        ([41, 66, 94], [205, 178, 232]),
        ([76, 52, 89], [225, 146, 174]),
    ];

    palettes
        .into_iter()
        .enumerate()
        .map(|(index, (low, high))| {
            let frame = RgbImage::from_fn(540, 360, |x, y| {
                let x = f64::from(x) / 540.0;
                let y = f64::from(y) / 360.0;

                let sun = (x - (0.36 + index as f64 * 0.045)).hypot((y - 0.40) * 0.67) < 0.105;
                let ridge = 0.60 + (x * 9.0 + index as f64).sin() * 0.07 + (x * 21.0).cos() * 0.029;

                let light = if sun {
                    1.0
                } else if y > ridge {
                    0.10 + ((x * 2.3 + y * 18.0).sin().abs() * 0.21 + y * 0.12)
                } else {
                    0.18 + y * 0.62
                };

                Rgb(std::array::from_fn(|i| {
                    (f64::from(low[i]) * (1.0 - light) + f64::from(high[i]) * light) as u8
                }))
            });
            let mut bytes = Cursor::new(Vec::new());

            DynamicImage::ImageRgb8(frame)
                .write_to(&mut bytes, ImageFormat::Jpeg)
                .unwrap();

            bytes.into_inner().into()
        })
        .collect()
}

fn make_clip(path: &Path) {
    let output = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=1280x720:rate=24",
            "-vf",
            "format=yuv420p",
            "-t",
            &CLIP_SECONDS.to_string(),
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
            "-crf",
            "25",
            "-movflags",
            "+faststart",
        ])
        .arg(path)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn handle_fixture(State(fixture): State<Fixture>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let token = request
        .headers()
        .get("x-emby-token")
        .and_then(|value| value.to_str().ok());

    if path == "/System/Info/Public" {
        assert!(token.is_none());

        let mut identity = fixture.auth[0]["response"].clone();

        identity["ServerName"] = json!(LIBRARY);

        return json_response(identity);
    }
    if path == "/Users/AuthenticateByName" {
        assert!(token.is_none());

        let body = body_json(request).await;

        assert_eq!(body["Username"], fixture.auth[1]["body"]["Username"]);
        assert_eq!(body["Pw"], fixture.auth[1]["body"]["Pw"]);

        return json_response(fixture.auth[1]["response"].clone());
    }

    assert_eq!(token, Some(TOKEN), "authentication missing at {path}");

    fixture.asked.lock().push(path.clone());

    if path.starts_with("/Sessions/Playing") {
        let body = body_json(request).await;

        fixture.reports.lock().push((path, body));

        return StatusCode::NO_CONTENT.into_response();
    }
    if let Some((id, _)) = path
        .strip_prefix("/Items/")
        .and_then(|path| path.split_once("/Images/"))
    {
        let index = id
            .strip_prefix("film-")
            .and_then(|index| index.parse::<usize>().ok())
            .unwrap_or_default();
        let image = fixture.art[index % fixture.art.len()].clone();

        return ([(header::CONTENT_TYPE, "image/jpeg")], image).into_response();
    }

    match path.as_str() {
        "/Users/Me" | "/Users/viewer" => json_response(json!({"Id":"viewer"})),
        "/UserItems/Resume" | "/Users/viewer/Items/Resume" => json_response(json!({"Items":[fixture.films[0]]})),
        "/Shows/NextUp" | "/MediaSegments/movie" => json_response(json!({"Items":[]})),
        "/Users/viewer/Items/episode-1" => json_response(episode("episode-1", "Opening Signal", 1)),
        "/Users/viewer/Items/episode-2" => json_response(episode("episode-2", "Second Signal", 2)),
        "/Users/viewer/Items/series" => json_response(json!({
            "Id": "series", "Name": "Fixture Series", "Type": "Series", "ProductionYear": 2024,
        })),
        "/Shows/series/Seasons" => json_response(json!({"Items":[
            {"Id":"season", "Name":"Season 1", "Type":"Season", "IndexNumber":1}
        ]})),
        "/Shows/season/Seasons" => StatusCode::NOT_FOUND.into_response(),
        "/Items/episode-1/PlaybackInfo" | "/Items/episode-2/PlaybackInfo" => json_response(fixture.playback.clone()),
        "/MediaSegments/episode-1" => json_response(json!({"Items":[
            {"Type":"Intro","StartTicks":15_000_000,"EndTicks":60_000_000},
            {"Type":"Outro","StartTicks":170_000_000,"EndTicks":200_000_000}
        ]})),
        "/MediaSegments/episode-2" => json_response(json!({"Items":[]})),
        "/Videos/episode-1/stream" | "/Videos/episode-2/stream" => clip_response(fixture.clip, &request),
        "/Users/viewer/Items/Latest" => json_response(json!(fixture.films.as_slice())),
        "/Users/viewer/Views" => json_response(json!({"Items":[{"Id":"movies","Name":LIBRARY,"CollectionType":"movies"}]})),
        "/Items" => {
            let query = request.uri().query().unwrap_or_default();
            let query: std::collections::BTreeMap<_, _> = url::form_urlencoded::parse(query.as_bytes()).collect();

            if query.get("ParentId").is_some_and(|id| id == "season") {
                return json_response(json!({"TotalRecordCount":2,"Items":[
                    episode("episode-1", "Opening Signal", 1),
                    episode("episode-2", "Second Signal", 2)
                ]}));
            }
            if query.get("ParentId").is_some_and(|id| id == "series") {
                return json_response(json!({"TotalRecordCount":1,"Items":[
                    {"Id":"season", "Name":"Season 1", "Type":"Season", "IndexNumber":1}
                ]}));
            }

            let offset = query.get("StartIndex").and_then(|offset| offset.parse::<usize>().ok()).unwrap_or_default();
            let limit = query.get("Limit").and_then(|limit| limit.parse::<usize>().ok()).unwrap_or(fixture.films.len());

            let items = fixture.films.iter().skip(offset).take(limit).collect::<Vec<_>>();

            assert_eq!(query.get("ParentId").map(|id| id.as_ref()), Some("movies"));
            json_response(json!({"Items":items,"TotalRecordCount":fixture.films.len()}))
        }
        "/Users/viewer/Items/movie/LocalTrailers" => json_response(json!([
            {"Id":"remote","Name":"External","Type":"Trailer","MediaSources":[{
                "Id":"remote-source","Protocol":"Http","IsRemote":true,"Path":fixture.foreign,
                "SupportsDirectPlay":true,"MediaStreams":[{"Type":"Video"}]
            }]},
            {"Id":"t1","Name":"Signal preview","Type":"Trailer","RunTimeTicks":200_000_000,
             "MediaSources":[{"Id":"s1","Protocol":"File","Container":"mp4",
                "SupportsDirectPlay":true,"MediaStreams":[{"Type":"Video"}]}]}
        ])),
        "/Items/t1/PlaybackInfo" => {
            fixture.trailer_playback_info.store(true, Ordering::SeqCst);
            StatusCode::NOT_FOUND.into_response()
        }
        "/Videos/t1/stream" => {
            let query = request.uri().query().unwrap_or_default();

            assert!(query.contains("MediaSourceId=s1"));
            assert!(query.contains("Static=true"));

            if request.method() == "GET" {
                fixture.trailer_requested.store(true, Ordering::SeqCst);
            }
            clip_response(fixture.clip, &request)
        }
        "/Items/movie" | "/Users/viewer/Items/movie" => {
            let mut film = fixture.films[0].clone();

            film["MediaSources"] = json!([{
                "Id":"version-hd","SupportsDirectPlay":true,
                "MediaStreams":[{"Type":"Video","Height":720}]
            }]);
            json_response(film)
        },
        "/Items/movie/PlaybackInfo" => {
            let body = body_json(request).await;

            if body["MediaSourceId"] == "version-hd" {
                fixture.retry_requested.store(true, Ordering::SeqCst);
            }

            let start = body["StartTimeTicks"].as_u64();

            assert!(start.is_some_and(|ticks| ticks >= 20_000_000), "started at {start:?}");
            json_response(fixture.playback.clone())
        }
        "/Videos/movie/master.m3u8" => (
            [(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")],
            "#EXTM3U\n#EXT-X-MAP:URI=\"clip.mp4?token=test-token\"\n#EXTINF:20,\nclip.mp4?api_key=test-token\n#EXT-X-ENDLIST\n",
        ).into_response(),
        "/Videos/movie/stream" => {
            let target = if fixture.redirect_away.load(Ordering::Relaxed) {
                fixture.foreign.as_str()
            } else {
                "/Videos/movie/clip.mp4?api_key=test-token"
            };

            (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, target)]).into_response()
        }
        "/Videos/movie/clip.mp4" => {
            assert!(request.uri().query().is_none());

            fixture.media_requested.store(true, Ordering::Relaxed);

            let refused = fixture
                .refusals
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1))
                .is_ok();

            if refused {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            clip_response(fixture.clip, &request)
        }
        _ => panic!("unexpected fixture request {path}"),
    }
}

fn clip_response(clip: axum::body::Bytes, request: &Request) -> Response {
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("bytes="))
        .and_then(|value| value.split_once('-'));
    let size = clip.len();

    let (start, end) = range.map_or((0, size - 1), |(start, end)| {
        (
            start.parse::<usize>().unwrap(),
            end.parse::<usize>().unwrap_or(size - 1).min(size - 1),
        )
    });

    let body = if request.method() == "HEAD" {
        Body::empty()
    } else {
        Body::from(clip.slice(start..=end))
    };
    let mut response = Response::new(body);

    let headers = response.headers_mut();

    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(end - start + 1));

    if range.is_some() {
        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")).unwrap(),
        );
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }

    response
}

fn json_response(value: Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
        .into_response()
}

async fn body_json(request: Request) -> Value {
    let bytes = to_bytes(request.into_body(), 64 * 1024).await.unwrap();

    serde_json::from_slice(&bytes).unwrap()
}

fn wait_for(pump: &Pump, description: &str, predicate: impl Fn() -> bool) {
    wait_up_to(WAIT, pump, description, predicate);
}

fn wait_up_to(limit: Duration, pump: &Pump, description: &str, predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + limit;

    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );

        pump.step();
        std::thread::sleep(FRAME);
    }
}

fn capture_page(pump: &Pump, session: &crate::Session, output: Option<&Path>, file: &str) {
    pump.settle(|| !session.router.loading() && session.artwork.pending() == 0);

    if let Some(output) = output {
        save(&output.join(file), pump, PhysicalSize::new(1440, 900)).unwrap();
    }
}

#[test]
fn desktop_player_picture_menu_switches_fit_and_remembers_it() {
    const CHILD: &str = "AKARU_PICTURE_TEST_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::desktop_player_picture_menu_switches_fit_and_remembers_it",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let directory = tempfile::tempdir().unwrap();
    let clip = directory.path().join("picture.mp4");

    make_clip(&clip);

    let runtime = ui_runtime().unwrap();
    let app = runtime.block_on(async {
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("picture.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();
        Arc::new(app)
    });
    let options = Options::parse(
        [
            "--offline".to_owned(),
            "--clip".to_owned(),
            clip.to_str().unwrap().to_owned(),
        ]
        .into_iter(),
    )
    .unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app, None).unwrap();
    let video = ui.global::<crate::VideoData>();
    let rows = || video.get_menu_rows().iter().collect::<Vec<_>>();
    let picture_detail = || {
        rows()
            .into_iter()
            .find(|row| row.label == "Picture")
            .map(|row| row.detail.to_string())
    };

    let play = |label: &str| {
        session.router.open(Page::Player(PlayRequest::Title {
            key: TitleKey::AniList(akaru_app::AniListId::new(1)),
            series: Some("Fixture picture".into()),
            episode: Some(label.into()),
        }));
        wait_for(&pump, "the native player to advance", || {
            ui.get_page() == PageKind::Player && video.get_progress() > 0.01
        });
        video.invoke_toggle_pause();
        wait_for(&pump, "paused video", || video.get_paused());
    };

    session.router.start(Page::Home);
    play("First");
    video.invoke_open_menu(crate::VideoMenuKind::Settings);

    assert_eq!(picture_detail().as_deref(), Some("Fit"));

    video.invoke_pick(8);

    assert_eq!(video.get_menu(), crate::VideoMenuKind::Picture);

    let labels = rows()
        .into_iter()
        .map(|row| row.label.to_string())
        .collect::<Vec<_>>();

    assert_eq!(labels, ["Fit", "Fill", "Stretch", "Original size"]);
    assert!(rows()[0].selected);

    video.invoke_pick(1);

    assert_eq!(video.get_menu(), crate::VideoMenuKind::Settings);
    assert_eq!(picture_detail().as_deref(), Some("Fill"));

    video.invoke_back();
    wait_for(&pump, "leaving the player", || {
        ui.get_page() != PageKind::Player
    });
    play("Second");
    video.invoke_open_menu(crate::VideoMenuKind::Settings);

    assert_eq!(picture_detail().as_deref(), Some("Fill"));
}

#[test]
fn desktop_rewatch_prompt_survives_navigation_and_requires_consent() {
    use akaru_app::{
        AniListEntryPatch, AniListId, AniListKey, AniListKind, AniListScope, AniListStatus,
    };

    const CHILD: &str = "AKARU_REWATCH_TEST_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "screenshot::skeleton_test::desktop_rewatch_prompt_survives_navigation_and_requires_consent", "--nocapture"])
            .env(CHILD, "1").output().unwrap();

        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let directory = tempfile::tempdir().unwrap();
    let clip = directory.path().join("rewatch.mp4");

    make_clip(&clip);

    let id = AniListId::new(20993);
    let key = AniListKey::anime(id);
    let runtime = ui_runtime().unwrap();

    let (app, list) = runtime.block_on(async {
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("rewatch.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();

        let profile = app.tracking().unwrap();

        profile
            .anilist_edit(
                AniListScope::Local,
                key,
                AniListEntryPatch {
                    status: Some(AniListStatus::Completed),
                    progress: Some(1),
                    repeat: Some(2),
                    ..Default::default()
                },
            )
            .unwrap();

        let list = profile
            .anilist_list(AniListScope::Local, AniListKind::Anime)
            .unwrap();
        (Arc::new(app), list)
    });
    let options = Options::parse(
        [
            "--offline".to_owned(),
            "--clip".to_owned(),
            clip.to_str().unwrap().to_owned(),
        ]
        .into_iter(),
    )
    .unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app.clone(), None).unwrap();

    session.router.start(Page::Home);

    let video = ui.global::<crate::VideoData>();
    let prompt = ui.global::<crate::RewatchData>();
    let repeats = || {
        list.snapshot()
            .iter()
            .find(|entry| entry.key == key)
            .unwrap()
            .repeat
    };

    let finish = |label: &str| {
        session.router.open(Page::Player(PlayRequest::Title {
            key: TitleKey::AniList(id),
            series: Some("Fixture rewatch".into()),
            episode: Some(label.into()),
        }));
        wait_for(&pump, "the native player to advance", || {
            ui.get_page() == PageKind::Player
                && video.get_progress() > 0.01
                && video.get_progress() < 0.8
        });
        video.invoke_toggle_pause();
        wait_for(&pump, "paused movie", || video.get_paused());
        video.invoke_seek_to(0.94);
        wait_for(&pump, "rewatch threshold", || video.get_progress() > 0.9);

        assert_eq!(
            prompt.get_ticket(),
            0,
            "do not interrupt a still-playing title"
        );

        video.invoke_back();
        wait_for(
            &pump,
            "the exact finished run's prompt off the player",
            || ui.get_page() != PageKind::Player && prompt.get_ticket() != 0,
        );

        assert!(prompt.get_label().contains(label));
        prompt.get_ticket()
    };
    let declined = finish("First run");

    assert_eq!(repeats(), 2);

    let press = |key: slint::platform::Key| {
        assert!(ui.invoke_key(
            char::from(key).to_string().into(),
            false,
            false,
            false,
            false,
            false
        ));
    };

    assert!(!prompt.get_online());

    press(slint::platform::Key::Return);

    assert_eq!(prompt.get_ticket(), 0);
    assert_eq!(repeats(), 2);

    let accepted = finish("Second run");

    assert_ne!(declined, accepted);

    prompt.invoke_answer(declined, true);

    assert_eq!(
        prompt.get_ticket(),
        accepted,
        "a stale click must not answer the next run"
    );
    assert_eq!(repeats(), 2);

    press(slint::platform::Key::RightArrow);

    assert!(prompt.get_record_selected());

    press(slint::platform::Key::Return);
    wait_for(&pump, "one recorded rewatch", || repeats() == 3);
    prompt.invoke_answer(accepted, true);

    assert_eq!(repeats(), 3);
    assert_eq!(prompt.get_ticket(), 0);

    let old = finish("Old profile");

    session.runtime.block_on(async {
        let other = app
            .create_profile("Other fixture".into(), None)
            .await
            .unwrap();

        app.switch_profile(other.id, None).await.unwrap();
    });
    prompt.invoke_answer(old, true);

    assert_eq!(prompt.get_ticket(), 0);
    assert!(
        app.tracking()
            .unwrap()
            .anilist_list(AniListScope::Local, AniListKind::Anime)
            .unwrap()
            .snapshot()
            .is_empty()
    );
}

#[test]
fn live_tv_is_opt_in_and_survives_an_unavailable_guide() {
    use slint::{LogicalPosition, platform::WindowEvent};

    use crate::{LiveTvData, SettingsData, Tip, navigation::RAIL_LIVE_TV};

    const CHILD: &str = "AKARU_LIVE_TV_FLOW_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::live_tv_is_opt_in_and_survives_an_unavailable_guide",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        return;
    }

    let runtime = ui_runtime().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut fixtures: Vec<Value> = serde_json::from_str(AUTH).unwrap();

    fixtures.truncate(2);
    fixtures.extend([
        json!({"method":"GET", "path":"/LiveTv/Channels", "status":404, "response":{}}),
        json!({"method":"GET", "path":"/LiveTv/Channels", "response":{"TotalRecordCount":1,
            "Items":[{"Id":"news", "Name":"News", "ChannelNumber":"1"}]}}),
        json!({"method":"GET", "path":"/LiveTv/Programs", "status":404, "response":{}}),
    ]);

    let replay = Replay::start(&serde_json::to_string(&fixtures).unwrap());
    let app = runtime.block_on(async {
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("live-tv.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();
        app.sign_in_with_password(
            MediaBrowserKind::Jellyfin,
            vec![replay.base.to_string()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();
        Arc::new(app)
    });

    let options = Options::parse(std::iter::empty()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app.clone(), None).unwrap();
    let guide = Page::LiveTv(akaru_app::LiveTvTab::Guide);
    let live_settings = Page::Settings(akaru_app::SettingsTab::LiveTv);
    let hover_third_rail_slot = || {
        let layout = ui.global::<crate::ShellLayout>();

        layout.set_edge(crate::NavigationEdge::Left);
        layout.set_navigation_labels(crate::NavigationLabels::IconsOnly);
        for x in [220.0, 40.0] {
            ui.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, 166.0),
            });
            pump.step();
        }

        let tip = ui.global::<Tip>();

        assert!(tip.get_open());
        tip.get_text()
    };

    assert!(!app.live_tv_enabled());
    assert!(
        ui.get_bar_more()
            .iter()
            .find(|row| row.key == RAIL_LIVE_TV)
            .unwrap()
            .hidden
    );
    assert!(ui.get_rail_top().iter().all(|row| row.key != RAIL_LIVE_TV));

    session.router.start(guide.clone());

    assert_eq!(session.router.current(), live_settings);
    assert_eq!(hover_third_rail_slot(), "Music");

    let settings = ui.global::<SettingsData>();

    assert!(
        settings
            .get_rows()
            .iter()
            .any(|row| row.id == "live-tv.enabled" && !row.checked)
    );

    settings.invoke_change("live-tv.enabled".into(), "true".into());
    wait_for(&pump, "Live TV opt-in", || ui.get_live_tv_enabled());

    assert!(app.live_tv_enabled());
    assert!(
        ui.get_bar_more()
            .iter()
            .any(|row| row.key == RAIL_LIVE_TV && !row.hidden)
    );
    assert_eq!(hover_third_rail_slot(), "Live TV");

    ui.invoke_navigate(RAIL_LIVE_TV);

    let live = ui.global::<LiveTvData>();

    wait_for(&pump, "the missing channel list to be reported", || {
        !live.get_loading() && live.get_notice().kind == crate::NoticeKind::Failed
    });

    assert_eq!(session.router.current(), guide);
    assert_eq!(live.get_lineup().row_count(), 0);

    live.invoke_refresh();
    wait_for(&pump, "the channel list after refreshing", || {
        !live.get_loading() && live.get_lineup().row_count() == 1
    });

    assert_eq!(live.get_notice().title, "Some channels couldn’t be loaded");
    assert!(!live.get_notice().help.contains("404"));

    pump.step();
    live.invoke_jump_now();
    live.invoke_viewport(800.0, 0.0, 960.0, 480.0);
    for _ in 0..10 {
        pump.step();
    }

    assert_eq!(live.get_visible_channels().row_count(), 1);
    assert_eq!(live.get_visible_programmes().row_count(), 0);

    session.router.open(live_settings.clone());
    settings.invoke_change("live-tv.enabled".into(), "false".into());
    wait_for(&pump, "Live TV opt-out", || !ui.get_live_tv_enabled());

    assert!(!app.live_tv_enabled());
    assert_eq!(hover_third_rail_slot(), "Music");

    session.router.open(guide);

    assert_eq!(session.router.current(), live_settings);

    let shows = |id: &str| settings.get_rows().iter().any(|row| row.id == id);

    session
        .router
        .open(Page::Settings(akaru_app::SettingsTab::MediaSources));

    assert!(shows("streaming.account:0") && shows("streaming.extensions"));

    session
        .router
        .open(Page::Settings(akaru_app::SettingsTab::OnlineStreaming));

    assert!(shows("streaming.dub") && !shows("streaming.account:0"));

    replay.finish();
}

#[test]
fn jellyfin_sign_in_browse_artwork_and_playback_report() {
    let output = std::env::var_os("AKARU_SKELETON_SCREENSHOTS").map(PathBuf::from);
    let runtime = ui_runtime().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let clip = output
        .as_deref()
        .unwrap_or(directory.path())
        .join("testsrc.mp4");

    if let Some(output) = &output {
        std::fs::create_dir_all(output).unwrap();
    }

    make_clip(&clip);

    let foreign = Replay::start("[]");
    let mut playback: Vec<Value> = serde_json::from_str(EMBY_PLAYBACK).unwrap();

    playback[4]["response"]["MediaSources"] = json!([{
        "Id":"version-hd", "SupportsDirectPlay":true, "Container":"mp4",
        "RunTimeTicks":CLIP_SECONDS * 10_000_000,
    }]);

    let fixture = Fixture {
        auth: Arc::new(serde_json::from_str(AUTH).unwrap()),
        playback: playback.remove(4)["response"].clone(),
        films: Arc::new(films()),
        clip: std::fs::read(&clip).unwrap().into(),
        art: Arc::new(gallery()),
        foreign: foreign.base.join("unexpected").unwrap().to_string(),
        redirect_away: Arc::new(AtomicBool::new(false)),
        media_requested: Arc::new(AtomicBool::new(false)),
        trailer_requested: Arc::new(AtomicBool::new(false)),
        trailer_playback_info: Arc::new(AtomicBool::new(false)),
        retry_requested: Arc::new(AtomicBool::new(false)),
        reports: Arc::new(Mutex::new(Vec::new())),
        asked: Arc::default(),
        refusals: Arc::default(),
    };

    let (address, app, server, secrets) = runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new()
            .fallback(handle_fixture)
            .with_state(fixture.clone());

        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let secrets = Arc::new(MemorySecretStore::default());
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("accounts.redb"),
                synthetic_catalog: false,
            },
            secrets.clone(),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();

        (address, Arc::new(app), server, secrets)
    });

    let options = Options::parse(std::iter::empty()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app.clone(), None).unwrap();

    session.router.start(Page::SignIn);
    wait_for(&pump, "sign-in page", || {
        session.router.current() == Page::SignIn
    });

    let sign_in = ui.global::<SignInData>();

    sign_in.invoke_choose(1);
    sign_in.set_server_url(address.into());
    sign_in.set_username("test-user".into());
    sign_in.set_password("test-password".into());
    sign_in.invoke_submit();

    wait_for(&pump, "Jellyfin password sign-in", || {
        sign_in.get_step() == SignInStep::Connected
    });
    sign_in.invoke_activate(0);

    let home = ui.global::<HomeData>();

    wait_for(&pump, "the populated Home page", || {
        home.get_continue_watching().row_count() == 1
    });
    capture_page(&pump, &session, output.as_deref(), "home.png");
    home.invoke_open_panel(1);

    let home_settings = Page::Settings(akaru_app::SettingsTab::Home);
    let settings = ui.global::<crate::SettingsData>();

    wait_for(&pump, "Home settings with server library choices", || {
        session.router.current() == home_settings
            && settings
                .get_rows()
                .iter()
                .any(|row| row.label == LIBRARY && row.id.starts_with("home.pin:"))
    });
    capture_page(&pump, &session, output.as_deref(), "home-settings.png");

    let pin = settings
        .get_rows()
        .iter()
        .find(|row| row.label == LIBRARY && row.id.starts_with("home.pin:"))
        .unwrap();

    settings.invoke_change(pin.id.clone(), "true".into());
    wait_for(&pump, "the pinned library setting", || {
        settings
            .get_rows()
            .iter()
            .any(|row| row.id == pin.id && row.checked)
    });
    settings.invoke_change("home.section:2".into(), "Position 2".into());
    wait_for(&pump, "the saved Home row order", || {
        settings
            .get_rows()
            .iter()
            .any(|row| row.label == "Recently added" && row.value == "Position 2")
    });
    session.router.open(Page::Home);
    wait_for(
        &pump,
        "Home with the pinned library and reordered rows",
        || {
            session.router.current() == Page::Home
                && home
                    .get_rails()
                    .row_data(1)
                    .is_some_and(|row| row.title == "Recently added")
                && home
                    .get_rails()
                    .iter()
                    .any(|row| row.title == LIBRARY && row.posters.row_count() > 0)
        },
    );

    assert!(home.get_banner().size().width > 0);

    let resume = home.get_continue_watching().row_data(0).unwrap();
    let video = ui.global::<VideoData>();

    home.invoke_open_episode(resume.id);
    wait_for(&pump, "Continue Watching playback", || {
        !fixture.reports.lock().is_empty()
    });

    assert_eq!(video.get_episode_title(), TITLE);

    video.invoke_open_menu(crate::VideoMenuKind::Settings);

    let settings_keys = || {
        video
            .get_menu_rows()
            .iter()
            .map(|row| row.key)
            .collect::<Vec<_>>()
    };

    assert!(!settings_keys().contains(&4));
    assert!(settings_keys().contains(&3));

    video.invoke_open_menu(crate::VideoMenuKind::None);

    let playing = session.router.current();
    let failure = ui.global::<crate::PlaybackFailure>();
    let has_stopped = || {
        fixture
            .reports
            .lock()
            .iter()
            .any(|(path, _)| path == "/Sessions/Playing/Stopped")
    };

    session.router.open(Page::resume(
        TitleKey::Server {
            server: app.servers().unwrap()[0].id.clone(),
            item: ServerItemId::new("movie"),
        },
        None,
    ));
    pump.run_for(Duration::from_secs(2));

    assert_eq!(session.router.current(), playing);
    assert!(!failure.get_visible());
    assert!(!video.get_paused());
    assert!(!has_stopped());

    fixture.asked.lock().clear();
    video.invoke_back();
    wait_for(&pump, "the stop from Continue Watching", has_stopped);
    wait_for(&pump, "Home after playback", || {
        session.router.current() == Page::Home
    });
    session.runtime.block_on(session.router.flush_reports());

    let resume_reports = std::mem::take(&mut *fixture.reports.lock());

    let asked = std::mem::take(&mut *fixture.asked.lock());
    let asked_at = |wanted: &str| asked.iter().position(|path| path == wanted).unwrap();

    assert_eq!(resume_reports[0].0, "/Sessions/Playing");
    assert_eq!(
        resume_reports.last().unwrap().0,
        "/Sessions/Playing/Stopped"
    );
    assert!(
        resume_reports[0].1["PositionTicks"].as_u64().unwrap() >= 18_000_000,
        "{resume_reports:?}"
    );
    assert!(asked_at("/Sessions/Playing/Progress") < asked_at("/UserItems/Resume"));

    let plays = || video.get_status().is_empty() && video.get_progress() > 0.0;

    fixture.refusals.store(5, Ordering::SeqCst);
    home.invoke_open_episode(resume.id);
    wait_for(&pump, "a film whose server was busy at first", || {
        assert!(!failure.get_visible());
        matches!(session.router.current(), Page::Player(_)) && plays()
    });

    assert_eq!(fixture.refusals.load(Ordering::SeqCst), 0);

    video.invoke_back();
    wait_for(&pump, "Home after the busy server", || {
        session.router.current() == Page::Home
    });

    fixture.refusals.store(usize::MAX, Ordering::SeqCst);
    home.invoke_open_episode(resume.id);
    wait_for(&pump, "the note that the film is fetched again", || {
        video.get_status() == "Reconnecting…"
    });
    wait_for(&pump, "the reason for a server that stays busy", || {
        failure.get_visible()
    });

    assert_eq!(failure.get_reason(), "The server didn’t send the film");
    assert!(failure.get_can_try_again());

    fixture.refusals.store(0, Ordering::SeqCst);
    failure.invoke_try_again();
    wait_for(&pump, "the film after trying again", || {
        !failure.get_visible() && plays()
    });

    video.invoke_back();
    wait_for(&pump, "Home after trying again", || {
        session.router.current() == Page::Home
    });
    session.runtime.block_on(session.router.flush_reports());
    fixture.reports.lock().clear();

    session.router.open(Page::Libraries);

    let libraries = ui.global::<LibrariesData>();

    wait_for(&pump, "the Libraries page", || {
        libraries.get_tiles().row_count() == 1
    });

    let shelf = libraries.get_tiles().row_data(0).unwrap();

    assert_eq!(shelf.name, LIBRARY);

    libraries.invoke_open_library(shelf.key);

    let library = ui.global::<LibraryData>();

    wait_for(&pump, "the first library page", || {
        library.get_posters().row_count() == 12
    });
    library.invoke_window_changed(0, 11);
    capture_page(&pump, &session, output.as_deref(), "library.png");

    assert_eq!(library.get_count(), "12");

    let first = library.get_posters().row_data(0).unwrap();

    assert_eq!(first.title, TITLE);
    assert!(first.cover.size().width > 0);

    library.invoke_open_title(first.id);

    let title = ui.global::<TitleData>();

    wait_for(&pump, "the server title page", || {
        title.get_header().title == TITLE
    });
    capture_page(&pump, &session, output.as_deref(), "title.png");

    assert!(title.get_header().banner.size().width > 0);

    // Only the supported local video should appear. Merely opening the title
    // must not start a transfer or invoke ordinary watch-session preparation.
    wait_for(&pump, "local trailer discovery", || {
        title.get_trailers().row_count() > 0
    });

    let trailers = title.get_trailers();

    assert_eq!(trailers.row_count(), 1);
    assert!(trailers.row_data(0).unwrap().starts_with("Signal preview"));
    assert!(!fixture.trailer_requested.load(Ordering::SeqCst));

    let original = session.router.current();
    let Page::Title(movie_key) = &original else {
        panic!("expected movie title");
    };
    let watched = app.server_item_watched(movie_key);
    let queued = app.queued_items().unwrap().len();

    capture_page(&pump, &session, output.as_deref(), "title-trailers.png");

    title.invoke_play_trailer(0);
    wait_for(&pump, "native trailer playback", || {
        matches!(
            session.router.current(),
            Page::Player(PlayRequest::Trailer(_))
        ) && fixture.trailer_requested.load(Ordering::SeqCst)
            && video.get_progress() > 0.01
    });
    video.invoke_toggle_pause();
    wait_for(&pump, "paused trailer", || video.get_paused());
    video.invoke_seek_to(0.9);
    wait_for(&pump, "trailer near the end", || {
        video.get_progress() > 0.85
    });

    assert!(video.get_skip_label().is_empty());
    assert!(video.get_up_next().is_empty());
    assert_eq!(video.get_countdown(), 0);
    assert!(!video.get_can_advance());
    assert!(video.get_trailer());
    assert_eq!(title.get_header().title, TITLE);

    capture_page(&pump, &session, output.as_deref(), "trailer-player.png");
    {
        use slint::{
            LogicalPosition,
            platform::{PointerEventButton, WindowEvent},
        };
        // Close in the title strip above the inset 1120×630 player at 1440×900.
        let position = LogicalPosition::new(1230., 135.);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
    }
    wait_for(&pump, "original movie after closing trailer", || {
        session.router.current() == original && title.get_header().title == TITLE
    });
    session.runtime.block_on(session.router.flush_reports());

    assert!(fixture.reports.lock().is_empty());
    assert!(!fixture.trailer_playback_info.load(Ordering::SeqCst));
    assert_eq!(app.server_item_watched(movie_key), watched);
    assert_eq!(app.queued_items().unwrap().len(), queued);
    // A vanished explicit version must not silently fall back. The replacement
    // must target this exact item, retain resume, and wait for confirmation.
    fixture.retry_requested.store(false, Ordering::SeqCst);

    let recovery_server = app.servers().unwrap()[0].id.clone();
    let item = ServerItemId::new("movie");

    let key = TitleKey::Server {
        server: recovery_server.clone(),
        item: item.clone(),
    };
    let available = akaru_app::Availability::ServerItem {
        server: recovery_server.clone(),
        item: item.clone(),
        version: None,
    };
    let chosen = akaru_app::Availability::ServerItem {
        server: recovery_server,
        item,
        version: Some(akaru_app::VersionId::new("vanished")),
    };
    let recovery = ui.global::<crate::PlaybackFailure>();

    session.router.open(Page::Player(PlayRequest::Catalog {
        episode: Box::new(akaru_app::EpisodeCard {
            title_key: key.clone(),
            reference: akaru_app::EpisodeRef::Movie,
            season: None,
            title: TITLE.into(),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: vec![available],
        }),
        chosen: Some(chosen),
        series: TITLE.into(),
    }));
    wait_for(&pump, "verified replacement edition", || {
        recovery.get_visible() && recovery.get_alternative().contains("720p")
    });

    assert_eq!(recovery.get_reason(), "This version won’t play");
    assert_eq!(session.router.current(), original);
    assert!(fixture.reports.lock().is_empty());
    assert!(
        session
            .runtime
            .block_on(app.another_edition(
                &key,
                &akaru_app::VersionId::new("version-hd"),
                None,
                None,
            ))
            .is_none()
    );

    capture_page(&pump, &session, output.as_deref(), "playback-recovery.png");

    assert!(!fixture.retry_requested.load(Ordering::SeqCst));

    recovery.invoke_retry();
    wait_for(&pump, "explicit alternate copy playback", || {
        matches!(
            session.router.current(),
            Page::Player(PlayRequest::AnotherEdition(_))
        ) && !fixture.reports.lock().is_empty()
    });

    assert!(!recovery.get_visible());
    assert!(fixture.retry_requested.load(Ordering::SeqCst));
    assert!(
        fixture.reports.lock()[0].1["PositionTicks"]
            .as_u64()
            .unwrap()
            >= 18_000_000
    );

    video.invoke_back();
    wait_for(&pump, "return after explicit alternate copy", || {
        session.router.current() == original
    });
    session.runtime.block_on(session.router.flush_reports());
    fixture.reports.lock().clear();

    session.runtime.block_on(async {
        let server_id = app.servers().unwrap()[0].id.clone();
        let key = TitleKey::Server {
            server: server_id.clone(),
            item: ServerItemId::new("movie"),
        };
        let playback = Arc::new(
            app.prepare_playback(key, PlayOptions::default())
                .await
                .unwrap(),
        );
        let relay = StreamRelay::start(playback.clone()).await.unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        fixture.redirect_away.store(true, Ordering::Relaxed);

        let direct = relay.resource(&playback.source.parts[0].url).unwrap();
        let denied = client.get(direct).send().await.unwrap();

        assert_eq!(denied.status(), StatusCode::FORBIDDEN);

        fixture.redirect_away.store(false, Ordering::Relaxed);

        let manifest = relay
            .resource(
                &playback.source.parts[0]
                    .url
                    .replace("/stream?", "/master.m3u8?"),
            )
            .unwrap();
        let text = client
            .get(manifest)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        assert!(text.contains("#EXT-X-MAP:URI=\"http://127.0.0.1:"));
        assert!(!text.contains(TOKEN));
        assert!(!text.contains("api_key"));

        let query = akaru_app::ServerLibraryQuery {
            page_size: Some(5),
            ..Default::default()
        };
        let page = app
            .server_library(server_id, LibraryId::new("movies"), query)
            .await
            .unwrap();
        let mut updates = page.subscribe().unwrap();

        assert_eq!(page.total_count(), Some(12));
        assert_eq!(page.view().snapshot().len(), 5);
        assert!(matches!(
            updates.recv().await,
            Some(akaru_app::ViewUpdate::Snapshot(_))
        ));
        assert!(page.load_more());

        let next = tokio::time::timeout(WAIT, updates.recv()).await.unwrap();

        assert!(matches!(next, Some(akaru_app::ViewUpdate::Diffs(_))));
        assert_eq!(page.view().snapshot().len(), 10);
    });

    title.invoke_play();

    wait_for(&pump, "the first timeline report", || {
        !fixture.reports.lock().is_empty()
    });
    wait_for(&pump, "the periodic timeline report", || {
        fixture.reports.lock().len() >= 2
    });
    video.invoke_toggle_pause();
    wait_for(&pump, "the paused timeline report", || {
        fixture.reports.lock().len() >= 3
    });
    wait_for(&pump, "the rendered player still", || {
        video.get_still().size().width > 0
    });

    pump.run_for(Duration::from_millis(450));
    if let Some(output) = &output {
        save(
            &output.join("player.png"),
            &pump,
            PhysicalSize::new(1440, 900),
        )
        .unwrap();
    }

    video.invoke_seek_to(0.55);
    wait_for(&pump, "the seek timeline report", || {
        fixture.reports.lock().len() >= 4
    });
    video.invoke_toggle_pause();
    wait_for(&pump, "resumed playback", || {
        fixture.reports.lock().len() >= 5
    });
    video.invoke_seek_to(0.94);
    wait_for(&pump, "the near-end seek report", || {
        fixture.reports.lock().len() >= 6
    });
    video.invoke_back();
    wait_for(&pump, "the stopped timeline report", || {
        fixture.reports.lock().len() >= 7
    });
    wait_for(&pump, "the title page after the film", || {
        session.router.current() == original
    });

    let reports = fixture.reports.lock();

    assert_eq!(
        reports
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        [
            "/Sessions/Playing",
            "/Sessions/Playing/Progress",
            "/Sessions/Playing/Progress",
            "/Sessions/Playing/Progress",
            "/Sessions/Playing/Progress",
            "/Sessions/Playing/Progress",
            "/Sessions/Playing/Stopped",
        ]
    );
    assert_eq!(reports[0].1["PlayMethod"], "DirectPlay");
    assert_eq!(reports[0].1["PlaySessionId"], "playback-session");
    assert!(reports[0].1["PositionTicks"].as_u64().unwrap() >= 18_000_000);
    assert_eq!(reports[1].1["IsPaused"], false);
    assert!(
        reports[1].1["PositionTicks"].as_u64().unwrap() >= 40_000_000,
        "{reports:?}"
    );
    assert_eq!(reports[2].1["IsPaused"], true);
    assert_eq!(reports[3].1["IsPaused"], true);
    assert!(reports[3].1["PositionTicks"].as_u64().unwrap() >= 105_000_000);
    assert_eq!(reports[4].1["IsPaused"], false);
    assert_eq!(reports[6].1["Failed"], false);
    assert!(reports[6].1["PositionTicks"].as_u64().unwrap() >= 180_000_000);
    assert!(fixture.media_requested.load(Ordering::Relaxed));

    drop(reports);
    session.runtime.block_on(session.router.flush_reports());

    let key = TitleKey::Server {
        server: app.servers().unwrap()[0].id.clone(),
        item: ServerItemId::new("movie"),
    };

    assert_eq!(app.server_item_watched(&key), Some(true));

    session
        .runtime
        .block_on(app.set_playback_preferences(
            app.active_profile().unwrap().id,
            akaru_app::PlaybackPreferences {
                auto_play_next: true,
                force_opengl: true,
                ..Default::default()
            },
        ))
        .unwrap();

    let episode = TitleKey::Server {
        server: app.servers().unwrap()[0].id.clone(),
        item: ServerItemId::new("episode-1"),
    };

    #[cfg(target_os = "linux")]
    let (_bus, client) = {
        let (bus, address) = super::mpris_test::PrivateBus::start();
        let client = session
            .runtime
            .block_on(zbus::connection::Builder::address(address.clone()).build())
            .unwrap();

        session.router.set_test_mpris_bus(address);

        (bus, client)
    };

    session.router.open(Page::Player(PlayRequest::Title {
        key: episode,
        series: Some("Fixture Series".into()),
        episode: Some("Opening Signal".into()),
    }));
    wait_for(&pump, "fixture episode playback", || {
        video.get_episode_title() == "Opening Signal" && video.get_progress() > 0.01
    });
    video.invoke_seek_to(0.11);
    wait_for(&pump, "Skip intro", || {
        video.get_skip_label() == "Skip intro"
    });
    video.invoke_toggle_pause();
    wait_for(&pump, "paused episode", || video.get_paused());

    use slint::platform::{Key, WindowEvent};

    let press = |key: Key| {
        let text: slint::SharedString = key.into();

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    };
    let focus = ui.global::<crate::FocusState>();
    let ids = ui.global::<crate::Ids>();

    video.invoke_open_menu(crate::VideoMenuKind::Settings);

    assert!(
        video
            .get_menu_rows()
            .iter()
            .any(|row| { row.key == 4 && row.label == "Use OpenGL after restart" && row.selected })
    );

    let mut remaining = settings_keys();

    remaining.retain(|key| *key != 4);
    focus.set_visible(true);
    for _ in 0..10 {
        if focus.get_row() == ids.get_player_menu_row() && focus.get_item() == 4 {
            break;
        }
        press(
            if focus.get_row() == ids.get_player_menu_row() && focus.get_index() > 4 {
                Key::UpArrow
            } else {
                Key::DownArrow
            },
        );
    }

    assert_eq!(focus.get_row(), ids.get_player_menu_row());
    assert_eq!(focus.get_item(), 4);

    press(Key::Return);
    wait_for(&pump, "OpenGL disabled in player and profile", || {
        settings_keys() == remaining && app.settings().unwrap().player.force_opengl == Some(false)
    });

    assert_eq!(focus.get_row(), ids.get_player_menu_row());
    assert!(remaining.contains(&focus.get_item()));

    video.invoke_open_menu(crate::VideoMenuKind::None);
    focus.set_visible(false);
    capture_page(&pump, &session, output.as_deref(), "skip-intro.png");
    video.invoke_skip_marker();
    wait_for(&pump, "the exact intro end", || {
        (video.get_progress() - 0.3).abs() < 0.006
    });

    assert!(video.get_skip_label().is_empty());

    video.invoke_seek_to(0.82);
    wait_for(&pump, "before the credits marker", || {
        (video.get_progress() - 0.82).abs() < 0.006
    });

    assert!(video.get_up_next().is_empty());

    video.invoke_toggle_pause();
    wait_for(&pump, "the next episode countdown", || {
        video.get_up_next() == "Episode 2"
            && video.get_next_title() == "Second Signal"
            && video.get_next_art().size().width > 0
            && video.get_countdown() > 0
    });
    capture_page(&pump, &session, output.as_deref(), "up-next.png");
    focus.set_visible(true);
    for _ in 0..15 {
        if focus.get_item() == 10 {
            break;
        }
        press(Key::RightArrow);
    }

    assert_eq!(focus.get_row(), ids.get_player_controls_row());
    assert_eq!(focus.get_item(), 10);

    press(Key::RightArrow);

    assert_eq!(focus.get_item(), 11);

    focus.set_visible(false);

    let countdown = Duration::from_secs(video.get_countdown().try_into().unwrap());

    wait_up_to(
        countdown + WAIT,
        &pump,
        "automatic playback of the second episode",
        || {
            video.get_episode_title() == "Second Signal"
                && video.get_status().is_empty()
                && video.get_can_seek()
        },
    );

    assert!(video.get_up_next().is_empty());
    assert!(video.get_next_title().is_empty());
    assert_eq!(video.get_next_art().size().width, 0);

    wait_for(&pump, "the second episode's start report", || {
        fixture
            .reports
            .lock()
            .iter()
            .any(|(path, body)| path == "/Sessions/Playing" && body["ItemId"] == "episode-2")
    });

    #[cfg(target_os = "linux")]
    {
        use super::mpris_test::{PLAYER, has_owner, proxy, read_metadata};

        let name = crate::mpris::bus_name();
        let runtime = &session.runtime;

        wait_for(&pump, "the second episode's media controls", || {
            runtime.block_on(has_owner(&client, &name))
        });

        let player = runtime.block_on(proxy(&client, &name, PLAYER));
        let available = |property| runtime.block_on(player.get_property::<bool>(property)).ok();

        wait_for(&pump, "previous episode only", || {
            available("CanGoPrevious") == Some(true) && available("CanGoNext") == Some(false)
        });
        wait_for(&pump, "cached episode artwork", || {
            runtime.block_on(async { read_metadata(&player).await.contains_key("mpris:artUrl") })
        });

        let metadata = runtime.block_on(read_metadata(&player));
        let artwork = <&str>::try_from(&metadata["mpris:artUrl"]).unwrap();
        let path = url::Url::parse(artwork).unwrap().to_file_path().unwrap();

        assert_eq!(
            <&str>::try_from(&metadata["xesam:title"]).unwrap(),
            "Second Signal"
        );
        assert_eq!(
            Vec::<String>::try_from(metadata["xesam:artist"].clone()).unwrap(),
            ["Fixture Series · S1 E2"]
        );
        assert!(artwork.starts_with("file://"));
        assert!(path.is_file());

        runtime
            .block_on(player.call::<_, _, ()>("Previous", &()))
            .unwrap();
        wait_for(
            &pump,
            "the first episode and the queued Next control",
            || {
                video.get_episode_title() == "Opening Signal"
                    && available("CanGoNext") == Some(true)
            },
        );

        assert_eq!(available("CanGoPrevious"), Some(false));
        assert_eq!(app.queued_items().unwrap()[0].title, "Second Signal");

        runtime
            .block_on(player.call::<_, _, ()>("Next", &()))
            .unwrap();
        wait_for(&pump, "the queued episode and Previous control", || {
            video.get_episode_title() == "Second Signal" && available("CanGoPrevious") == Some(true)
        });

        assert!(app.queued_items().unwrap().is_empty());

        let last = session.router.current();

        wait_for(&pump, "the queued episode to play", || {
            video.get_status().is_empty() && video.get_can_seek()
        });
        session.router.open(last.clone());
        wait_for(&pump, "the first episode instead of the next one", || {
            video.get_episode_title() == "Opening Signal" && video.get_can_seek()
        });

        assert_eq!(session.router.current(), last);

        let second = Page::resume(
            TitleKey::Server {
                server: app.servers().unwrap()[0].id.clone(),
                item: ServerItemId::new("episode-2"),
            },
            None,
        );

        session.router.start(second.clone());
        wait_for(&pump, "the last episode on its own page", || {
            session.router.current() == second && video.get_can_seek() && !video.get_paused()
        });
        video.invoke_seek_to(0.99);
        wait_for(&pump, "the end of the last episode", || {
            video.get_progress() > 0.99 && video.get_paused()
        });
        session.router.open(second.clone());
        wait_for(&pump, "the ended episode from its start", || {
            video.get_status().is_empty()
                && !video.get_paused()
                && (0.001..0.5).contains(&video.get_progress())
        });

        assert_eq!(session.router.current(), second);

        runtime
            .block_on(player.call::<_, _, ()>("Stop", &()))
            .unwrap();
        wait_for(&pump, "the title page after MPRIS Stop", || {
            matches!(session.router.current(), Page::Title(_))
                && !runtime.block_on(has_owner(&client, &name))
        });
    }

    session.router.shutdown_services();
    session.router.leave();
    session.runtime.block_on(session.router.flush_reports());
    session.runtime.block_on(app.shutdown());

    let runtime = session.runtime;

    drop(session.router);
    drop(session.artwork);
    drop(session.app);
    runtime.block_on(async move {
        drop(app);
    });
    runtime.block_on(async {
        let restored = App::start(
            StartConfig {
                database_path: directory.path().join("accounts.redb"),
                synthetic_catalog: true,
            },
            secrets,
        )
        .await
        .unwrap();

        assert_eq!(restored.restore_servers().await.unwrap().len(), 1);
        assert!(
            restored
                .home()
                .rails
                .iter()
                .any(|rail| rail.kind == akaru_app::RailKind::Trending)
        );

        drop(restored);
    });
    server.abort();
    foreign.finish();
}

#[derive(Clone)]
struct MusicFixture {
    clip: axum::body::Bytes,
    art: axum::body::Bytes,
    reports: Reports,
}

fn music_wav() -> Vec<u8> {
    let samples = 32_000u32;
    let rate = 8_000u32;
    let size = samples * 2;
    let mut wav = Vec::new();

    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());

    for sample in 0..samples {
        let amplitude =
            (sample as f32 * std::f32::consts::TAU * 220.0 / rate as f32).sin() * 1200.0;

        wav.extend((amplitude as i16).to_le_bytes());
    }

    wav
}

fn music_song(id: &str, title: &str, index: u32) -> Value {
    json!({
        "Id": id, "Name": title, "Type": "Audio", "IndexNumber": index,
        "AlbumId":"album", "Album":"Low Orbit", "Artists":["Night Atlas"],
        "AlbumPrimaryImageTag":"cover", "RunTimeTicks":40_000_000,
    })
}

async fn handle_music_fixture(State(fixture): State<MusicFixture>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let auth: Vec<Value> = serde_json::from_str(AUTH).unwrap();

    if path == "/System/Info/Public" {
        return json_response(auth[0]["response"].clone());
    }
    if path == "/Users/AuthenticateByName" {
        return json_response(auth[1]["response"].clone());
    }
    if path.starts_with("/Sessions/Playing") {
        let body = body_json(request).await;

        fixture.reports.lock().push((path, body));

        return StatusCode::NO_CONTENT.into_response();
    }

    match path.as_str() {
        "/Users/Me" | "/Users/viewer" => json_response(json!({"Id":"viewer"})),
        "/Users/viewer/Items/album" => json_response(json!({
            "Id":"album","Type":"MusicAlbum","Name":"Low Orbit","AlbumArtist":"Night Atlas","ImageTags":{"Primary":"cover"},
        })),
        "/Items" => json_response(json!({"Items":[
            music_song("song-1", "Signal at Dusk", 1),
            music_song("song-2", "The Last Frequency", 2),
        ],"TotalRecordCount":2})),
        "/Users/viewer/Items/song-1" => json_response(music_song("song-1", "Signal at Dusk", 1)),
        "/Users/viewer/Items/song-2" => {
            json_response(music_song("song-2", "The Last Frequency", 2))
        }
        "/Items/song-1/PlaybackInfo" | "/Items/song-2/PlaybackInfo" => json_response(json!({
            "PlaySessionId": path,
            "MediaSources":[{"Id":"original","Container":"wav","RunTimeTicks":40_000_000,"SupportsDirectPlay":true}],
        })),
        "/Items/album/Images/Primary" => {
            ([(header::CONTENT_TYPE, "image/jpeg")], fixture.art).into_response()
        }
        "/Audio/song-1/Lyrics" | "/Audio/song-2/Lyrics" => json_response(json!({
            "Lyrics":[{"Start":0,"Text":"Find the first signal"},{"Start":10000000,"Text":"Stay for the next one"}],
        })),
        "/Audio/song-1/stream" | "/Audio/song-2/stream" => {
            let mut response = clip_response(fixture.clip, &request);

            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"));
            response
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[test]
fn music_advances_reports_and_stays_paused_after_video() {
    const CHILD: &str = "AKARU_MUSIC_FLOW_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::music_advances_reports_and_stays_paused_after_video",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        return;
    }

    let runtime = ui_runtime().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let video = directory.path().join("music-test-video.mp4");
    let fixture = MusicFixture {
        clip: music_wav().into(),
        art: gallery().remove(0),
        reports: Arc::new(Mutex::new(Vec::new())),
    };

    make_clip(&video);

    let (app, target, server) = runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new()
            .fallback(handle_music_fixture)
            .with_state(fixture.clone());

        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("music.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();

        let connected = app
            .sign_in_with_password(
                MediaBrowserKind::Jellyfin,
                vec![address],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();
        let key = TitleKey::Server {
            server: connected.id,
            item: ServerItemId::new("album"),
        };

        (Arc::new(app), key, server)
    });
    let options = Options::parse(std::iter::empty()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app, None).unwrap();
    let music = ui.global::<MusicData>();

    session.router.start(Page::MusicDetail {
        key: target,
        kind: MusicKind::Album,
    });
    wait_for(&pump, "the album tracks", || {
        music.get_tracks().row_count() == 2
    });
    music.invoke_open(5, 0);
    wait_for(&pump, "a music track and the current lyric", || {
        music.get_current().title == "Signal at Dusk" && music.get_lyric() == 1
    });
    wait_for(&pump, "the next track and its play report", || {
        let reports = fixture.reports.lock();

        music.get_current().title == "The Last Frequency"
            && reports
                .iter()
                .any(|(path, report)| path == "/Sessions/Playing" && report["ItemId"] == "song-2")
    });

    session.router.open(Page::Player(PlayRequest::Local(video)));
    wait_for(&pump, "video with music paused", || {
        ui.get_page() == PageKind::Player && music.get_paused() && music.get_video()
    });

    assert!(session.router.back());

    wait_for(&pump, "the album with music still paused", || {
        ui.get_page() == PageKind::Music && music.get_paused() && !music.get_video()
    });

    music.invoke_control(MusicControl::Stop);
    wait_for(&pump, "music stopped", || !music.get_visible());
    session.router.shutdown_services();
    session.runtime.block_on(session.router.flush_reports());

    let reports = fixture.reports.lock();
    let first_stop = reports
        .iter()
        .position(|(path, report)| {
            path == "/Sessions/Playing/Stopped" && report["ItemId"] == "song-1"
        })
        .unwrap();
    let second_start = reports
        .iter()
        .position(|(path, report)| path == "/Sessions/Playing" && report["ItemId"] == "song-2")
        .unwrap();

    assert!(first_stop < second_start);
    assert_eq!(reports[first_stop].1["PositionTicks"], 40_000_000);
    assert!(reports.iter().any(|(path, report)| {
        path == "/Sessions/Playing/Progress"
            && report["ItemId"] == "song-2"
            && report["IsPaused"] == true
    }));

    server.abort();
}

#[test]
fn shift_keeps_a_clicked_field_in_editing() {
    use slint::platform::{Key, WindowEvent};

    use crate::{FieldFocus, FocusState, start_session};

    const CHILD: &str = "AKARU_CLICKED_FIELD_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::shift_keeps_a_clicked_field_in_editing",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}
{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = start_session(&ui, &options, Video::Headless).unwrap();
    let field = ui.global::<FieldFocus>();
    let press = |key: Key| {
        let text: slint::SharedString = key.into();

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };

    session.router.start(Page::SignIn);
    pump.step();
    ui.global::<SignInData>().set_step(SignInStep::Server);
    ui.global::<FocusState>().set_visible(false);
    field.set_editing(true);

    press(Key::Shift);

    assert!(field.get_editing());

    press(Key::Control);

    assert!(field.get_editing());
}

#[test]
fn search_shows_the_newest_text_and_keeps_it_through_advanced_search() {
    use slint::platform::{Key, WindowEvent};

    use crate::{FocusState, Ids, SearchData, SearchMode, start_session};

    const CHILD: &str = "AKARU_SEARCH_KEYS_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::search_shows_the_newest_text_and_keeps_it_through_advanced_search",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = start_session(&ui, &options, Video::Headless).unwrap();
    let search = ui.global::<SearchData>();
    let focus = ui.global::<FocusState>();
    let field = ui.global::<crate::FieldFocus>();
    let press = |text: slint::SharedString| {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };
    let advanced = || {
        let modifier: slint::SharedString = if cfg!(target_os = "macos") {
            Key::Meta
        } else {
            Key::Control
        }
        .into();

        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: modifier.clone(),
        });
        press("e".into());
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: modifier });
        pump.step();
    };

    session.router.start(crate::pages::search::query_page(
        "",
        akaru_app::SearchScope::All,
    ));
    wait_for(&pump, "Search", || ui.get_page() == PageKind::Search);
    wait_for(&pump, "the field", || field.get_editing());

    assert_eq!(search.get_mode(), SearchMode::Idle);
    assert_eq!(search.get_moods().row_count(), 8);

    for character in "Paper".chars() {
        press(character.to_string().into());
    }
    for _ in 0..5 {
        press(Key::Backspace.into());
    }
    for character in "Orbit".chars() {
        press(character.to_string().into());
    }

    assert_eq!(search.get_mode(), SearchMode::Stage);

    wait_for(&pump, "the best match", || {
        search.get_has_best() && !search.get_dimmed() && !search.get_busy()
    });

    assert_eq!(search.get_query(), "Orbit");
    assert_eq!(search.get_best().title, "Orbit of Ash");
    assert!(session.app.search_memory().unwrap().recent.is_empty());

    press(Key::DownArrow.into());

    assert!(!field.get_editing());
    assert_eq!(focus.get_section(), ui.global::<Ids>().get_search());
    assert_eq!(focus.get_row(), 7);

    advanced();
    wait_for(&pump, "the advanced search", || search.get_advanced());

    assert_eq!(search.get_mode(), SearchMode::Grid);
    assert_eq!(search.get_query(), "Orbit");
    assert_eq!(
        search.get_sentence().row_data(0).unwrap().text,
        "Everything"
    );

    wait_for(&pump, "the grid", || search.get_cards().row_count() > 0);

    press(Key::Escape.into());
    wait_for(&pump, "the stage again", || !search.get_advanced());

    assert_eq!(ui.get_page(), PageKind::Search);
    assert_eq!(search.get_query(), "Orbit");
    assert_eq!(search.get_mode(), SearchMode::Stage);

    session.router.leave();
    session.runtime.block_on(session.app.shutdown());
}

#[cfg(unix)]
fn ring_video() -> akaru_app::WebVideo {
    use akaru_app::{WebChoice, WebLink, WebQuality, WebVideo};

    let quality = |label: &str, height: Option<u32>, bytes| WebQuality {
        choice: WebChoice {
            id: "orbit".into(),
            format: label.replace(' ', "-"),
            audio: None,
        },
        label: label.into(),
        height,
        bytes: Some(bytes),
        video: WebLink::parse("https://example.org/orbit.mp4").unwrap(),
        audio: None,
        audio_only: height.is_none(),
        headers: Vec::new(),
        container: "mp4".into(),
    };

    WebVideo {
        link: WebLink::parse("https://example.org/watch").unwrap(),
        id: "orbit".into(),
        site: "Example".into(),
        title: "The rings of Saturn".into(),
        uploader: "Small Observatory".into(),
        picture: None,
        length: Some(Duration::from_secs(872)),
        live: false,
        qualities: vec![
            quality("1080p", Some(1080), 90_000_000),
            quality("360p", Some(360), 12_000_000),
            quality("Audio only", None, 3_000_000),
        ],
        subtitles: Vec::new(),
    }
}

#[cfg(unix)]
fn listed_ring(id: &str) -> akaru_app::WebVideo {
    akaru_app::WebVideo {
        link: akaru_app::WebLink::parse(&format!("https://example.org/{id}/watch")).unwrap(),
        id: id.into(),
        title: format!("Ring {id}"),
        qualities: Vec::new(),
        ..ring_video()
    }
}

#[cfg(unix)]
fn stand_in_helper() -> (tempfile::TempDir, std::path::PathBuf) {
    use std::{fs, os::unix::fs::PermissionsExt};

    let video = ring_video();
    let list = akaru_app::WebList {
        title: "All rings".into(),
        site: "Example".into(),
        entries: vec![listed_ring("a"), listed_ring("b")],
        count: 3,
    };

    let directory = tempfile::tempdir().unwrap();
    let program = directory.path().join("helper");

    let answer = |name: &str, kind: &str, mut value: serde_json::Value| {
        value["type"] = kind.into();
        fs::write(directory.path().join(name), format!("{value}\n")).unwrap();
    };
    let whole = |id: &str| akaru_app::WebVideo {
        qualities: video.qualities.clone(),
        ..listed_ring(id)
    };

    answer("video", "video", serde_json::to_value(&video).unwrap());
    answer("list", "list", serde_json::to_value(&list).unwrap());
    for id in ["a", "b"] {
        answer(id, "video", serde_json::to_value(whole(id)).unwrap());
    }
    fs::write(
        &program,
        r#"#!/bin/sh
read -r request
here=$(dirname "$0")
case "$request" in
    *'"type":"download"'*)
        file=$(printf '%s' "$request" | sed 's/.*"file":"\([^"]*\)".*/\1/')
        printf saved > "$file"
        printf '{"type":"done","file":"%s","bytes":5,"subtitles":[]}\n' "$file"
        ;;
    */a/watch*) cat "$here/a" ;;
    */b/watch*) cat "$here/b" ;;
    */watch*) cat "$here/video" ;;
    */list*) cat "$here/list" ;;
    *) echo '{"type":"failed","reason":"sign_in"}' ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

    (directory, program)
}

#[cfg(unix)]
#[test]
fn a_pasted_link_becomes_a_card_that_plays_and_saves() {
    use slint::platform::{Key, WindowEvent};

    use crate::{SpotlightData, VideoData, start_session};

    const CHILD: &str = "AKARU_LINK_FLOW_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let (_directory, program) = stand_in_helper();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::a_pasted_link_becomes_a_card_that_plays_and_saves",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("AKARU_YTDLP", program)
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = start_session(&ui, &options, Video::Headless).unwrap();
    let spotlight = ui.global::<SpotlightData>();
    let hold = |key: Key, down: bool| {
        let text = key.into();

        ui.window().dispatch_event(if down {
            WindowEvent::KeyPressed { text }
        } else {
            WindowEvent::KeyReleased { text }
        });
    };
    let press = |key: Key| {
        hold(key, true);
        hold(key, false);
        pump.step();
    };
    let summon = || {
        let modifier = if cfg!(target_os = "macos") {
            Key::Meta
        } else {
            Key::Control
        };

        hold(modifier, true);
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: "j".into() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: "j".into() });
        hold(modifier, false);
        pump.step();
    };
    let paste = |link: &str| {
        spotlight.set_query(link.into());
        spotlight.invoke_edited();
        pump.step();
    };
    let labels = || {
        spotlight
            .get_tools()
            .iter()
            .map(|tool| tool.label.to_string())
            .collect::<Vec<_>>()
    };

    let kept = |video: &akaru_app::WebVideo| {
        session
            .app
            .local_copy_by_key(&akaru_app::web_video_download_key(video))
    };

    session.router.start(Page::Home);
    pump.step();
    summon();
    wait_for(&pump, "Spotlight", || spotlight.get_open());

    paste("https://example.org/watch");

    assert!(spotlight.get_linked());
    assert!(spotlight.get_link().waiting);
    assert!(!spotlight.get_scoped());
    assert!(labels().is_empty());

    wait_for(&pump, "the video", || !spotlight.get_link().waiting);

    let card = spotlight.get_link();

    assert_eq!(card.title, "The rings of Saturn");
    assert_eq!(card.length, "14:32");
    assert_eq!(card.qualities.row_count(), 3);
    assert_eq!(card.quality, 0);
    assert!(
        card.source
            .starts_with("example.org · Small Observatory · ")
    );
    assert_eq!(labels(), ["Play", "Download", "Quality"]);

    press(Key::RightArrow);

    assert_eq!(spotlight.get_link().quality, 1);
    assert_ne!(spotlight.get_link().source, card.source);

    press(Key::RightArrow);
    press(Key::RightArrow);

    assert_eq!(spotlight.get_link().quality, 2);

    press(Key::LeftArrow);
    hold(Key::Shift, true);
    press(Key::Return);
    hold(Key::Shift, false);
    wait_for(&pump, "the closed Spotlight", || !spotlight.get_open());

    wait_for(&pump, "the saved file", || kept(&ring_video()).is_some());
    summon();
    paste("https://example.org/watch");
    wait_for(&pump, "the saved video", || {
        spotlight.get_linked() && !spotlight.get_link().waiting
    });

    assert!(spotlight.get_link().source.ends_with("In Downloads"));
    assert_eq!(spotlight.get_link().qualities.row_count(), 0);
    assert_eq!(labels(), ["Play", "Show in Downloads"]);

    paste("https://example.org/list");
    wait_for(&pump, "the playlist", || !spotlight.get_link().waiting);

    assert_eq!(
        spotlight.get_link().source,
        "example.org · First 2 of 3 videos"
    );
    assert_eq!(spotlight.get_groups().row_count(), 1);
    assert_eq!(labels(), ["Play the first", "Download the first 2"]);

    press(Key::DownArrow);

    assert_eq!(spotlight.get_row(), 0);
    assert_eq!(labels(), ["Play", "Download"]);

    hold(Key::Shift, true);
    press(Key::Return);
    hold(Key::Shift, false);
    wait_for(&pump, "the closed Spotlight", || !spotlight.get_open());

    wait_for(&pump, "the saved ring of the list", || {
        kept(&listed_ring("a")).is_some_and(|copy| copy.metadata.title == "Ring a")
    });
    summon();
    paste("/link example.org/members/1");
    wait_for(&pump, "the refusal", || !spotlight.get_status().is_empty());

    assert!(!spotlight.get_linked());
    assert!(spotlight.get_status().contains("sign-in"));
    assert_eq!(labels(), ["Open in browser"]);

    paste("https://example.org/list");
    wait_for(&pump, "the playlist again", || {
        spotlight.get_linked() && !spotlight.get_link().waiting
    });
    press(Key::DownArrow);
    press(Key::DownArrow);
    press(Key::Return);
    wait_for(&pump, "the player", || ui.get_page() == PageKind::Player);
    wait_for(&pump, "the title of the video", || {
        ui.global::<VideoData>().get_episode_title() == "Ring b"
    });

    assert!(!spotlight.get_open());

    session.router.leave();
    session.runtime.block_on(session.app.shutdown());
}

#[test]
fn spotlight_keyboard_opens_ranked_search_results_and_restores_the_query() {
    use slint::platform::{Key, WindowEvent};

    use crate::{FieldFocus, SearchData, SpotlightData, start_session};

    const CHILD: &str = "AKARU_SPOTLIGHT_FLOW_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::skeleton_test::spotlight_keyboard_opens_ranked_search_results_and_restores_the_query",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}
{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = start_session(&ui, &options, Video::Headless).unwrap();
    let spotlight = ui.global::<SpotlightData>();
    let search = ui.global::<SearchData>();
    let press = |text: slint::SharedString| {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };
    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };

    let press_modified = |text: &str| {
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: modifier.into(),
        });
        press(text.into());
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: modifier.into(),
        });
    };

    session.router.start(Page::Home);
    pump.step();
    press_modified("j");
    wait_for(&pump, "Spotlight", || spotlight.get_open());

    press(Key::Escape.into());

    assert!(!spotlight.get_open());

    press("s".into());
    wait_for(&pump, "Spotlight again", || spotlight.get_open());

    assert_eq!(spotlight.get_query(), "");
    assert!(!spotlight.get_scoped());
    assert_eq!(spotlight.get_groups().row_count(), 0);
    assert_eq!(
        spotlight
            .get_tools()
            .iter()
            .map(|tool| tool.label.to_string())
            .collect::<Vec<_>>(),
        ["Resume", "Details", "Commands", "Advanced search"]
    );

    for character in "Orbit".chars() {
        press(character.to_string().into());
    }

    wait_for(&pump, "covers from the library", || {
        spotlight.get_covers().row_count() >= 1 && !spotlight.get_waiting()
    });

    assert_eq!(spotlight.get_query(), "Orbit");
    assert_eq!(spotlight.get_cover(), 0);
    assert_eq!(spotlight.get_row(), -1);

    assert!(spotlight.get_scoped());

    press(Key::DownArrow.into());

    let everywhere = spotlight
        .get_tools()
        .iter()
        .position(|tool| tool.label == "Search everywhere")
        .unwrap();

    while spotlight.get_tool() < everywhere as i32 {
        let before = spotlight.get_tool();

        press(Key::RightArrow.into());

        assert_eq!(spotlight.get_tool(), before + 1);
    }

    press(Key::Return.into());
    wait_for(&pump, "Global Search", || ui.get_page() == PageKind::Search);
    wait_for(&pump, "the best match", || search.get_has_best());

    assert_eq!(search.get_query(), "Orbit");
    assert_eq!(search.get_best().title, "Orbit of Ash");
    assert!(ui.global::<FieldFocus>().get_editing());

    press(Key::DownArrow.into());

    assert!(!ui.global::<FieldFocus>().get_editing());

    if !search.get_best().action.is_empty() {
        press(Key::RightArrow.into());
    }
    press(Key::Return.into());
    wait_for(&pump, "the matching title", || {
        ui.get_page() == PageKind::Title
    });

    assert_eq!(ui.global::<TitleData>().get_header().title, "Orbit of Ash");

    press(Key::Escape.into());
    wait_for(&pump, "restored Search", || {
        ui.get_page() == PageKind::Search
    });

    assert_eq!(search.get_query(), "Orbit");
    assert!(ui.global::<FieldFocus>().get_editing());

    press(Key::DownArrow.into());

    assert!(!ui.global::<FieldFocus>().get_editing());

    press_modified("j");
    wait_for(&pump, "Spotlight over Search", || spotlight.get_open());

    for character in "Paper".chars() {
        press(character.to_string().into());
    }

    press_modified("e");
    wait_for(&pump, "advanced search", || search.get_advanced());

    assert!(!spotlight.get_open());
    assert_eq!(search.get_query(), "Paper");

    session.router.leave();
    session.runtime.block_on(session.app.shutdown());
}
