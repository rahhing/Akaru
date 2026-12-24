use std::{
    collections::BTreeMap,
    io::Cursor,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use jiff::Timestamp;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::{net::TcpListener, task::JoinHandle};

pub(super) const USER: &str = "test-user";
pub(super) const PASSWORD: &str = "test-password";
pub(super) const FILM: &str = "Signal Over the Sound";
pub(super) const SERIES: &str = "Harbour Lights";
pub(super) const EPISODES: [&str; 4] = [
    "Opening Signal",
    "Second Signal",
    "The Long Pier",
    "Low Water",
];
pub(super) const ALBUM: &str = "Low Orbit";
pub(super) const SONGS: [&str; 2] = ["Signal at Dusk", "The Last Frequency"];
pub(super) const LENGTH: u64 = 40;

pub(super) const CHANNELS: [&str; 2] = ["Island One", "Tide TV"];
pub(super) const PROGRAMMES: [&str; 3] = ["Morning Ferry", "The Harbour Report", "Night Tides"];

pub(super) const OPEN_CLIP: &str = "/open/clip.mkv";

pub(super) const LATER_EPISODE: &str = "The Tide Returns";

const TOKEN: &str = "test-token";
const HOUR: i64 = 3600;
const TICKS: u64 = 10_000_000;
const LARGEST_BODY: usize = 64 * 1024;
const PIECES: usize = 60;
const OVERVIEW: &str = "A radio operator on a remote island picks up a signal that changes what \
     they know about the coast, and the people waiting on the other side.";
const FILMS: [&str; 12] = [
    FILM,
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
];
const PALETTES: [([u8; 3], [u8; 3]); 6] = [
    ([26, 63, 91], [236, 149, 85]),
    ([28, 44, 80], [95, 173, 206]),
    ([29, 86, 85], [240, 216, 144]),
    ([87, 38, 43], [241, 161, 98]),
    ([41, 66, 94], [205, 178, 232]),
    ([76, 52, 89], [225, 146, 174]),
];

#[derive(Clone, Debug)]
pub(super) struct Report {
    pub(super) path: String,
    pub(super) body: Value,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Brand {
    Jellyfin,
    Emby,
}

impl Brand {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Jellyfin => "Jellyfin",
            Self::Emby => "Emby",
        }
    }

    fn product(self) -> &'static str {
        match self {
            Self::Jellyfin => "Jellyfin Server",
            Self::Emby => "Emby Server",
        }
    }

    fn version(self) -> &'static str {
        match self {
            Self::Jellyfin => "10.11.0",
            Self::Emby => "4.9.5",
        }
    }
}

struct Stage {
    brand: Brand,
    broadcast: PathBuf,
    clip: Bytes,
    song: Bytes,
    art: Vec<Bytes>,
    reports: Mutex<Vec<Report>>,
    unknown: Mutex<Vec<String>>,
    slow: AtomicBool,
    continued: AtomicBool,
}

pub(super) struct Theatre {
    pub(super) brand: Brand,
    pub(super) address: String,
    stage: Arc<Stage>,
    task: JoinHandle<()>,
}

impl Theatre {
    pub(super) async fn start(folder: &Path, brand: Brand) -> Self {
        let clip = folder.join("clip.mkv");
        let song = folder.join("song.wav");
        let broadcast = folder.join("broadcast");

        make_clip(&clip);
        make_song(&song);
        make_broadcast(&broadcast);

        let stage = Arc::new(Stage {
            brand,
            broadcast,
            clip: std::fs::read(&clip).unwrap().into(),
            song: std::fs::read(&song).unwrap().into(),
            art: gallery(),
            reports: Mutex::default(),
            unknown: Mutex::default(),
            slow: AtomicBool::new(false),
            continued: AtomicBool::new(false),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(answer).with_state(stage.clone());

        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        Self {
            brand,
            address,
            stage,
            task,
        }
    }

    pub(super) fn reports(&self) -> Vec<Report> {
        self.stage.reports.lock().clone()
    }

    pub(super) fn unknown(&self) -> Vec<String> {
        self.stage.unknown.lock().clone()
    }

    pub(super) fn add_a_season(&self) {
        self.stage.continued.store(true, Ordering::Relaxed);
    }

    pub(super) fn send_slowly(&self, slow: bool) {
        self.stage.slow.store(slow, Ordering::Relaxed);
    }

    pub(super) fn forget(&self) {
        self.stage.reports.lock().clear();
    }

    pub(super) fn close(&self) {
        self.task.abort();
    }
}

impl Drop for Theatre {
    fn drop(&mut self) {
        self.close();
    }
}

fn run_ffmpeg(arguments: &[&str], output: &Path) {
    let done = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(arguments)
        .arg(output)
        .output()
        .unwrap();

    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}

pub(super) fn make_clip(path: &Path) {
    let words = path.with_extension("srt");
    let length = LENGTH.to_string();

    std::fs::write(
        &words,
        "1\n00:00:00,000 --> 00:00:39,000\nThe signal comes from the old pier.\n",
    )
    .unwrap();

    run_ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220",
            "-i",
            words.to_str().unwrap(),
            "-t",
            &length,
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "1:a",
            "-map",
            "2:s",
            "-map",
            "2:s",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
            "-crf",
            "28",
            "-c:a",
            "flac",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=eng",
            "-metadata:s:s:0",
            "language=eng",
            "-metadata:s:s:1",
            "language=deu",
        ],
        path,
    );
}

fn make_song(path: &Path) {
    run_ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:sample_rate=8000",
            "-t",
            "8",
            "-c:a",
            "pcm_s16le",
        ],
        path,
    );
}

fn make_broadcast(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();

    run_ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220",
            "-t",
            "40",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
            "-g",
            "48",
            "-c:a",
            "aac",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-f",
            "hls",
        ],
        &folder.join("live.m3u8"),
    );
}

pub(super) fn gallery() -> Vec<Bytes> {
    PALETTES
        .iter()
        .enumerate()
        .map(|(index, (low, high))| {
            let frame = RgbImage::from_fn(540, 360, |x, y| {
                let x = f64::from(x) / 540.0;
                let y = f64::from(y) / 360.0;

                let sun = (x - (0.36 + index as f64 * 0.045)).hypot((y - 0.40) * 0.67) < 0.105;
                let ridge = 0.60 + (x * 9.0 + index as f64).sin() * 0.07;

                let light = if sun {
                    1.0
                } else if y > ridge {
                    0.10 + (x * 2.3 + y * 18.0).sin().abs() * 0.21 + y * 0.12
                } else {
                    0.18 + y * 0.62
                };

                Rgb(std::array::from_fn(|part| {
                    (f64::from(low[part]) * (1.0 - light) + f64::from(high[part]) * light) as u8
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

fn film(index: usize) -> Value {
    json!({
        "Id": format!("film-{index}"),
        "Name": FILMS[index],
        "Type": "Movie",
        "ProductionYear": 2024 + index % 3,
        "Overview": OVERVIEW,
        "RunTimeTicks": LENGTH * TICKS,
        "ImageTags": {"Primary": "poster"},
        "BackdropImageTags": ["backdrop"],
        "Genres": ["Drama", "Mystery"],
        "UserData": {"PlaybackPositionTicks": if index == 0 { 4 * TICKS } else { 0 }},
    })
}

fn series() -> Value {
    json!({
        "Id": "series",
        "Name": SERIES,
        "Type": "Series",
        "ProductionYear": 2025,
        "Overview": OVERVIEW,
        "ImageTags": {"Primary": "poster"},
        "BackdropImageTags": ["backdrop"],
        "Genres": ["Drama"],
        "ProviderIds": {"Tvdb": "42", "Tmdb": "8"},
        "RecursiveItemCount": EPISODES.len(),
    })
}

fn season() -> Value {
    json!({
        "Id": "season",
        "Name": "Season 1",
        "Type": "Season",
        "SeriesId": "series",
        "IndexNumber": 1,
        "ImageTags": {"Primary": "poster"},
    })
}

fn later_season() -> Value {
    let mut later = season();

    later["Id"] = json!("later");
    later["Name"] = json!("Season 2");
    later["IndexNumber"] = json!(2);
    later
}

fn later_episode() -> Value {
    let mut later = episode(0);

    later["Id"] = json!("return-0");
    later["Name"] = json!(LATER_EPISODE);
    later["ParentId"] = json!("later");
    later["SeasonId"] = json!("later");
    later["ParentIndexNumber"] = json!(2);
    later
}

fn episode(index: usize) -> Value {
    json!({
        "Id": format!("episode-{index}"),
        "Name": EPISODES[index],
        "Type": "Episode",
        "ParentId": "season",
        "SeasonId": "season",
        "SeriesId": "series",
        "SeriesName": SERIES,
        "Overview": OVERVIEW,
        "ParentIndexNumber": 1,
        "IndexNumber": index + 1,
        "RunTimeTicks": LENGTH * TICKS,
        "ImageTags": {"Primary": "poster"},
    })
}

fn album() -> Value {
    json!({
        "Id": "album",
        "Type": "MusicAlbum",
        "Name": ALBUM,
        "AlbumArtist": "Night Atlas",
        "ImageTags": {"Primary": "cover"},
    })
}

fn song(index: usize) -> Value {
    json!({
        "Id": format!("song-{index}"),
        "Name": SONGS[index],
        "Type": "Audio",
        "IndexNumber": index + 1,
        "AlbumId": "album",
        "Album": ALBUM,
        "Artists": ["Night Atlas"],
        "AlbumPrimaryImageTag": "cover",
        "RunTimeTicks": 8 * TICKS,
    })
}

fn channels() -> Value {
    let rows: Vec<_> = CHANNELS
        .iter()
        .enumerate()
        .map(|(index, name)| {
            json!({
                "Id": format!("channel-{index}"),
                "Name": name,
                "ChannelNumber": (index + 1).to_string(),
                "ImageTags": {"Primary": "logo"},
            })
        })
        .collect();

    json!({"Items": rows, "TotalRecordCount": CHANNELS.len()})
}

fn guide() -> Value {
    let this_hour = Timestamp::now().as_second() / HOUR * HOUR;
    let clock = |hours: i64| {
        Timestamp::from_second(this_hour + hours * HOUR)
            .unwrap()
            .to_string()
    };
    let rows: Vec<_> = CHANNELS
        .iter()
        .enumerate()
        .flat_map(|(channel, _)| {
            PROGRAMMES
                .iter()
                .enumerate()
                .map(move |(index, title)| (channel, index, *title))
        })
        .map(|(channel, index, title)| {
            let start = 2 * index as i64;

            json!({
                "Id": format!("programme-{channel}-{index}"),
                "ChannelId": format!("channel-{channel}"),
                "Name": title,
                "Overview": OVERVIEW,
                "IsSeries": true,
                "StartDate": clock(start),
                "EndDate": clock(start + 2),
            })
        })
        .collect();

    json!({"Items": rows, "TotalRecordCount": CHANNELS.len() * PROGRAMMES.len()})
}

fn broadcast(id: &str) -> Value {
    json!({
        "PlaySessionId": "live-session",
        "MediaSources": [{
            "Id": "live-source",
            "LiveStreamId": "live-stream",
            "SupportsDirectPlay": false,
            "SupportsDirectStream": false,
            "TranscodingUrl": format!("/videos/{id}/live.m3u8?LiveStreamId=live-stream"),
        }],
    })
}

fn numbered(id: &str) -> Option<Value> {
    let (kind, number) = id.rsplit_once('-')?;
    let index = number.parse::<usize>().ok()?;

    match kind {
        "film" if index < FILMS.len() => Some(film(index)),
        "episode" if index < EPISODES.len() => Some(episode(index)),
        "song" if index < SONGS.len() => Some(song(index)),
        _ => None,
    }
}

fn item(id: &str) -> Option<Value> {
    match id {
        "series" => Some(series()),
        "season" => Some(season()),
        "later" => Some(later_season()),
        "return-0" => Some(later_episode()),
        "album" => Some(album()),
        _ => numbered(id),
    }
}

fn listed(items: Vec<Value>, query: &BTreeMap<String, String>) -> Value {
    let number = |name: &str| query.get(name).and_then(|value| value.parse().ok());
    let total = items.len();
    let start = number("StartIndex").unwrap_or(0);

    let limit = number("Limit").unwrap_or(total);

    json!({
        "Items": items.into_iter().skip(start).take(limit).collect::<Vec<_>>(),
        "TotalRecordCount": total,
    })
}

fn all_seasons(continued: bool) -> Vec<Value> {
    let mut seasons = vec![season()];

    if continued {
        seasons.push(later_season());
    }
    seasons
}

fn all_films() -> Vec<Value> {
    (0..FILMS.len()).map(film).collect()
}

fn all_episodes() -> Vec<Value> {
    (0..EPISODES.len()).map(episode).collect()
}

fn all_songs() -> Vec<Value> {
    (0..SONGS.len()).map(song).collect()
}

fn found(query: &BTreeMap<String, String>) -> Vec<Value> {
    let kinds = query
        .get("IncludeItemTypes")
        .map(String::as_str)
        .unwrap_or_default();

    if let Some(term) = query.get("SearchTerm") {
        let term = term.to_lowercase();
        let named = |entry: &Value| {
            entry["Name"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().contains(&term))
        };

        return all_films()
            .into_iter()
            .chain([series()])
            .filter(named)
            .filter(|entry| kinds.is_empty() || kinds.contains(entry["Type"].as_str().unwrap()))
            .collect();
    }

    if query.get("AlbumIds").is_some_and(|album| album == "album") {
        return all_songs();
    }

    match query.get("ParentId").map(String::as_str) {
        Some("films") => all_films(),
        Some("shows") => vec![series()],
        Some("series") => vec![season()],
        Some("season") => all_episodes(),
        Some("later") => vec![later_episode()],
        Some("album") => all_songs(),
        Some("music") if kinds.contains("MusicAlbum") => vec![album()],
        Some("music") if kinds.contains("Audio") => all_songs(),
        _ => Vec::new(),
    }
}

fn answer_json(value: Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
        .into_response()
}

fn streams() -> Value {
    json!([
        {"Type": "Video", "Index": 0, "Codec": "h264", "Width": 1280, "Height": 720},
        {"Type": "Audio", "Index": 1, "Codec": "flac", "Language": "jpn", "Channels": 1},
        {"Type": "Audio", "Index": 2, "Codec": "flac", "Language": "eng", "Channels": 1},
        {"Type": "Subtitle", "Index": 3, "Codec": "subrip", "Language": "eng"},
        {"Type": "Subtitle", "Index": 4, "Codec": "subrip", "Language": "deu"},
    ])
}

fn playback(id: &str, stage: &Stage) -> Value {
    let (container, length, size, streams) = if id.starts_with("song") {
        ("wav", 8, stage.song.len(), json!([]))
    } else {
        ("mkv", LENGTH, stage.clip.len(), streams())
    };

    json!({
        "PlaySessionId": format!("play-{id}"),
        "MediaSources": [{
            "Id": format!("{id}-source"),
            "Name": "720p",
            "Container": container,
            "Size": size,
            "RunTimeTicks": length * TICKS,
            "SupportsDirectPlay": true,
            "MediaStreams": streams,
        }],
    })
}

fn segments(id: &str) -> Value {
    if id.starts_with("episode") {
        json!({"Items": [
            {"Type": "Intro", "StartTicks": 0, "EndTicks": 12 * TICKS},
            {"Type": "Outro", "StartTicks": 34 * TICKS, "EndTicks": LENGTH * TICKS},
        ]})
    } else {
        json!({"Items": []})
    }
}

pub(super) fn part_of(request: &Request, bytes: &Bytes, slow: bool) -> Response {
    let last = bytes.len() - 1;
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("bytes="))
        .and_then(|value| value.split_once('-'))
        .map(|(start, end)| {
            (
                start.parse::<usize>().unwrap(),
                end.parse::<usize>().unwrap_or(last).min(last),
            )
        });

    let (start, end) = range.unwrap_or((0, last));

    let part = bytes.slice(start..=end);

    let body = match (request.method().as_str(), slow) {
        ("HEAD", _) => Body::empty(),
        (_, true) => Body::from_stream(trickle(part)),
        _ => Body::from(part),
    };
    let mut response = Response::new(body);

    let headers = response.headers_mut();

    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(end - start + 1));

    if range.is_some() {
        let place = format!("bytes {start}-{end}/{}", bytes.len());

        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&place).unwrap(),
        );
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }

    response
}

fn trickle(bytes: Bytes) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> {
    let size = bytes.len().div_ceil(PIECES);

    futures_util::stream::unfold(bytes, move |mut rest| async move {
        if rest.is_empty() {
            return None;
        }

        tokio::time::sleep(Duration::from_millis(250)).await;

        let piece = rest.split_to(size.min(rest.len()));

        Some((Ok(piece), rest))
    })
}

async fn answer(State(stage): State<Arc<Stage>>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let query: BTreeMap<String, String> =
        url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let parts: Vec<_> = path.trim_matches('/').split('/').collect();

    if path == "/System/Info/Public" {
        return answer_json(json!({
            "Id": "stand-in",
            "ServerName": "Screening Room",
            "ProductName": stage.brand.product(),
            "Version": stage.brand.version(),
        }));
    }
    if path == "/Users/AuthenticateByName" {
        let body = to_bytes(request.into_body(), LARGEST_BODY).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();

        if body["Username"] != USER || body["Pw"] != PASSWORD {
            return StatusCode::UNAUTHORIZED.into_response();
        }

        return answer_json(json!({
            "AccessToken": TOKEN,
            "User": {"Id": "viewer", "Policy": {"IsAdministrator": true}},
        }));
    }

    if path == OPEN_CLIP {
        return part_of(&request, &stage.clip, false);
    }

    let token = request.headers().get("x-emby-token");

    assert_eq!(token.unwrap(), TOKEN, "{path} was asked without signing in");

    match parts.as_slice() {
        ["Users", "Me" | "viewer"] => answer_json(json!({"Id": "viewer"})),
        ["Users", "viewer", "Views"] => answer_json(json!({"Items": [
            {"Id": "films", "Name": "Films", "CollectionType": "movies"},
            {"Id": "shows", "Name": "Series", "CollectionType": "tvshows"},
            {"Id": "music", "Name": "Records", "CollectionType": "music"},
        ]})),
        ["UserItems", "Resume"] | ["Users", "viewer", "Items", "Resume"] => {
            answer_json(json!({"Items": [film(0)]}))
        }
        ["Users", "viewer", "Items", "Latest"] => {
            let films = all_films();

            answer_json(match query.get("ParentId").map(String::as_str) {
                Some("shows") => json!([series()]),
                Some("music") => json!([album()]),
                _ => json!(films),
            })
        }
        ["Shows", "NextUp"] => answer_json(json!({"Items": [episode(0)]})),
        ["Shows", "series", "Seasons"] => {
            answer_json(json!({"Items": all_seasons(stage.continued.load(Ordering::Relaxed))}))
        }
        ["Shows", "season" | "later", "Seasons"] => StatusCode::NOT_FOUND.into_response(),
        ["Users", "viewer", "Items", _, "LocalTrailers"] => answer_json(json!([])),
        ["Shows", "series", "Episodes"] => {
            let mut episodes = all_episodes();

            if stage.continued.load(Ordering::Relaxed) {
                episodes.push(later_episode());
            }
            if let Some(season) = query.get("SeasonId") {
                episodes.retain(|episode| episode["SeasonId"] == season.as_str());
            }
            answer_json(listed(episodes, &query))
        }
        ["MediaSegments", id] => answer_json(segments(id)),
        ["Items"] | ["Users", "viewer", "Items"] => answer_json(listed(found(&query), &query)),
        ["LiveTv", "Channels"] => answer_json(channels()),
        ["LiveTv", "Programs"] => answer_json(guide()),
        ["LiveTv", "Timers", "Defaults"] => answer_json(json!({})),
        ["LiveTv", "Timers" | "SeriesTimers" | "Recordings"] => {
            answer_json(json!({"Items": [], "TotalRecordCount": 0}))
        }
        ["videos", _, file] => match std::fs::read(stage.broadcast.join(file)) {
            Ok(bytes) => part_of(&request, &bytes.into(), false),
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        },
        ["Items", id, "PlaybackInfo"] if id.starts_with("channel") => answer_json(broadcast(id)),
        ["Items", id, "PlaybackInfo"] => answer_json(playback(id, &stage)),
        ["Items", id, "Images", ..] => {
            let index = id
                .rsplit('-')
                .next()
                .and_then(|number| number.parse::<usize>().ok())
                .unwrap_or(4);
            let picture = stage.art[index % stage.art.len()].clone();

            ([(header::CONTENT_TYPE, "image/jpeg")], picture).into_response()
        }
        ["Items", id] | ["Users", "viewer", "Items", id] => {
            item(id).map_or_else(|| StatusCode::NOT_FOUND.into_response(), answer_json)
        }
        ["Videos", _, "index.bif"] => StatusCode::NOT_FOUND.into_response(),
        ["Videos", _, "stream", ..] => {
            part_of(&request, &stage.clip, stage.slow.load(Ordering::Relaxed))
        }
        ["Audio", _, "stream", ..] => part_of(&request, &stage.song, false),
        ["Audio", _, "Lyrics"] => answer_json(json!({"Lyrics": [
            {"Start": 0, "Text": "Find the first signal"},
            {"Start": 2 * TICKS, "Text": "Stay for the next one"},
        ]})),
        ["Artists", "AlbumArtists"] => answer_json(json!({"Items": [
            {"Id": "artist", "Name": "Night Atlas", "Type": "MusicArtist"},
        ], "TotalRecordCount": 1})),
        ["Sessions" | "LiveStreams", ..]
        | ["UserPlayedItems", ..]
        | ["Users", "viewer", "PlayedItems", ..] => {
            let body = to_bytes(request.into_body(), LARGEST_BODY).await.unwrap();
            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);

            stage.reports.lock().push(Report { path, body });
            StatusCode::NO_CONTENT.into_response()
        }
        _ => {
            stage
                .unknown
                .lock()
                .push(format!("{} {}", request.method(), request.uri()));
            StatusCode::NOT_FOUND.into_response()
        }
    }
}
