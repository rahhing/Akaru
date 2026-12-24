use std::{collections::BTreeMap, fs};

use jiff::Timestamp;
use serde_json::{Value, json};

use crate::{
    Service,
    hall::{Answer, Asked, Hall},
    props::SONG_SECONDS,
    words::{
        ALBUM, CHANNELS, EPISODES, FILM, LATER_EPISODE, OVERVIEW, PASSWORD, PROGRAMMES, SERIES,
        SONGS, USER,
    },
};

const TOKEN: &str = "test-token";
const HOUR: i64 = 3600;
const TICKS: u64 = 10_000_000;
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

pub(crate) fn answer(hall: &Hall, brand: Service, asked: &Asked) -> Answer {
    let parts = asked.parts();
    let query = &asked.query;

    match parts.as_slice() {
        ["System", "Info", "Public"] => return Answer::Json(about(brand)),
        ["Users", "AuthenticateByName"] => {
            let body = asked.json();

            if body["Username"] != USER || body["Pw"] != PASSWORD {
                return Answer::Refused;
            }

            return Answer::Json(json!({
                "AccessToken": TOKEN,
                "User": {"Id": "viewer", "Policy": {"IsAdministrator": true}},
            }));
        }
        _ => {}
    }

    if asked.said("x-emby-token") != TOKEN {
        return Answer::Refused;
    }

    let shelf = Shelf {
        ticks: hall.props.clip.seconds * TICKS,
    };

    Answer::Json(match parts.as_slice() {
        ["Users", "Me" | "viewer"] => json!({"Id": "viewer"}),
        ["Users", "viewer", "Views"] => json!({"Items": [
            {"Id": "films", "Name": "Films", "CollectionType": "movies"},
            {"Id": "shows", "Name": "Series", "CollectionType": "tvshows"},
            {"Id": "music", "Name": "Records", "CollectionType": "music"},
        ]}),
        ["UserItems", "Resume"] | ["Users", "viewer", "Items", "Resume"] => {
            json!({"Items": [shelf.film(0)]})
        }
        ["Users", "viewer", "Items", "Latest"] => match query.get("ParentId").map(String::as_str) {
            Some("shows") => json!([series()]),
            Some("music") => json!([album()]),
            _ => json!(shelf.all_films()),
        },
        ["Shows", "NextUp"] => json!({"Items": [shelf.episode(0)]}),
        ["Shows", "series", "Seasons"] => json!({"Items": all_seasons(hall.is_continued())}),
        ["Users", "viewer", "Items", _, "LocalTrailers"] => json!([]),
        ["Shows", "series", "Episodes"] => {
            let mut episodes = shelf.all_episodes();

            if hall.is_continued() {
                episodes.push(shelf.later_episode());
            }
            if let Some(season) = query.get("SeasonId") {
                episodes.retain(|episode| episode["SeasonId"] == season.as_str());
            }

            listed(episodes, query)
        }
        ["MediaSegments", id] => shelf.segments(id),
        ["Items"] | ["Users", "viewer", "Items"] => listed(shelf.found(query), query),
        ["LiveTv", "Channels"] => channels(),
        ["LiveTv", "Programs"] => guide(),
        ["LiveTv", "Timers", "Defaults"] => json!({}),
        ["LiveTv", "Timers" | "SeriesTimers" | "Recordings"] => {
            json!({"Items": [], "TotalRecordCount": 0})
        }
        ["Items", id, "PlaybackInfo"] if id.starts_with("channel") => broadcast(id),
        ["Items", id, "PlaybackInfo"] => playback(id, hall),
        ["Items", id, "Images", ..] => return Answer::picture(hall.props.art(number_of(id))),
        ["Items", id] | ["Users", "viewer", "Items", id] => match shelf.item(id) {
            Some(item) => item,
            None => return Answer::Absent,
        },
        ["videos", _, file] => {
            return match fs::read(hall.props.broadcast.join(file)) {
                Ok(bytes) => asked.part_of(&bytes.into()),
                Err(_) => Answer::Absent,
            };
        }
        ["Videos", _, "stream", ..] => {
            return asked.slow_part_of(&hall.props.clip.bytes, &hall.slow);
        }
        ["Audio", _, "stream", ..] => return asked.part_of(&hall.props.song.bytes),
        ["Audio", _, "Lyrics"] => json!({"Lyrics": [
            {"Start": 0, "Text": "Find the first signal"},
            {"Start": 2 * TICKS, "Text": "Stay for the next one"},
        ]}),
        ["Artists", "AlbumArtists"] => json!({"Items": [
            {"Id": "artist", "Name": "Night Atlas", "Type": "MusicArtist"},
        ], "TotalRecordCount": 1}),
        ["Sessions" | "LiveStreams" | "UserPlayedItems", ..]
        | ["Users", "viewer", "PlayedItems", ..] => json!({}),
        ["Shows", "season" | "later", "Seasons"] | ["Videos", _, "index.bif"] => {
            return Answer::Absent;
        }
        _ => return Answer::Unknown,
    })
}

fn about(brand: Service) -> Value {
    let (product, version) = if brand == Service::Emby {
        ("Emby Server", "4.9.5")
    } else {
        ("Jellyfin Server", "10.11.0")
    };

    json!({
        "Id": brand.name(),
        "ServerName": "Screening Room",
        "ProductName": product,
        "Version": version,
    })
}

fn number_of(id: &str) -> usize {
    id.rsplit('-')
        .next()
        .and_then(|number| number.parse().ok())
        .unwrap_or(4)
}

struct Shelf {
    ticks: u64,
}

impl Shelf {
    fn film(&self, index: usize) -> Value {
        json!({
            "Id": format!("film-{index}"),
            "Name": FILMS[index],
            "Type": "Movie",
            "ProductionYear": 2024 + index % 3,
            "Overview": OVERVIEW,
            "RunTimeTicks": self.ticks,
            "ImageTags": {"Primary": "poster"},
            "BackdropImageTags": ["backdrop"],
            "Genres": ["Drama", "Mystery"],
            "UserData": {"PlaybackPositionTicks": if index == 0 { self.ticks / 10 } else { 0 }},
        })
    }

    fn later_episode(&self) -> Value {
        let mut later = self.episode(0);

        later["Id"] = json!("return-0");
        later["Name"] = json!(LATER_EPISODE);
        later["ParentId"] = json!("later");
        later["SeasonId"] = json!("later");
        later["ParentIndexNumber"] = json!(2);
        later
    }

    fn episode(&self, index: usize) -> Value {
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
            "RunTimeTicks": self.ticks,
            "ImageTags": {"Primary": "poster"},
        })
    }

    fn item(&self, id: &str) -> Option<Value> {
        match id {
            "series" => Some(series()),
            "season" => Some(season()),
            "later" => Some(later_season()),
            "return-0" => Some(self.later_episode()),
            "album" => Some(album()),
            _ => {
                let (kind, number) = id.rsplit_once('-')?;
                let index = number.parse::<usize>().ok()?;

                match kind {
                    "film" if index < FILMS.len() => Some(self.film(index)),
                    "episode" if index < EPISODES.len() => Some(self.episode(index)),
                    "song" if index < SONGS.len() => Some(song(index)),
                    _ => None,
                }
            }
        }
    }

    fn all_films(&self) -> Vec<Value> {
        (0..FILMS.len()).map(|index| self.film(index)).collect()
    }

    fn all_episodes(&self) -> Vec<Value> {
        (0..EPISODES.len())
            .map(|index| self.episode(index))
            .collect()
    }

    fn found(&self, query: &BTreeMap<String, String>) -> Vec<Value> {
        let kinds = query
            .get("IncludeItemTypes")
            .map(String::as_str)
            .unwrap_or_default();
        let text =
            |entry: &Value, field: &str| entry[field].as_str().unwrap_or_default().to_owned();

        if let Some(term) = query.get("SearchTerm") {
            let term = term.to_lowercase();

            return self
                .all_films()
                .into_iter()
                .chain([series()])
                .filter(|entry| text(entry, "Name").to_lowercase().contains(&term))
                .filter(|entry| kinds.is_empty() || kinds.contains(&text(entry, "Type")))
                .collect();
        }

        if query.get("AlbumIds").is_some_and(|album| album == "album") {
            return all_songs();
        }

        match query.get("ParentId").map(String::as_str) {
            Some("films") => self.all_films(),
            Some("shows") => vec![series()],
            Some("series") => vec![season()],
            Some("season") => self.all_episodes(),
            Some("later") => vec![self.later_episode()],
            Some("album") => all_songs(),
            Some("music") if kinds.contains("MusicAlbum") => vec![album()],
            Some("music") if kinds.contains("Audio") => all_songs(),
            _ => Vec::new(),
        }
    }

    fn segments(&self, id: &str) -> Value {
        if id.starts_with("episode") {
            json!({"Items": [
                {"Type": "Intro", "StartTicks": 0, "EndTicks": self.ticks * 3 / 10},
                {"Type": "Outro", "StartTicks": self.ticks * 85 / 100, "EndTicks": self.ticks},
            ]})
        } else {
            json!({"Items": []})
        }
    }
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
        "RunTimeTicks": SONG_SECONDS * TICKS,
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
            .unwrap_or_default()
            .to_string()
    };
    let rows: Vec<_> = (0..CHANNELS.len())
        .flat_map(|channel| (0..PROGRAMMES.len()).map(move |index| (channel, index)))
        .map(|(channel, index)| {
            let start = 2 * index as i64;

            json!({
                "Id": format!("programme-{channel}-{index}"),
                "ChannelId": format!("channel-{channel}"),
                "Name": PROGRAMMES[index],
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

fn all_songs() -> Vec<Value> {
    (0..SONGS.len()).map(song).collect()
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

fn playback(id: &str, hall: &Hall) -> Value {
    let (container, film, streams) = if id.starts_with("song") {
        ("wav", &hall.props.song, json!([]))
    } else {
        ("mkv", &hall.props.clip, streams())
    };

    json!({
        "PlaySessionId": format!("play-{id}"),
        "MediaSources": [{
            "Id": format!("{id}-source"),
            "Name": "720p",
            "Container": container,
            "Size": film.bytes.len(),
            "RunTimeTicks": film.seconds * TICKS,
            "SupportsDirectPlay": true,
            "MediaStreams": streams,
        }],
    })
}
