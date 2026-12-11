use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use akaru_metadata::{LookupEndpoints, LookupProvider, TitleLookup};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

const TVMAZE: &str = include_str!("fixtures/lookup-tvmaze.json");
const KITSU: &str = include_str!("fixtures/lookup-kitsu.json");
const JIKAN: &str = include_str!("fixtures/lookup-jikan.json");
const WIKIDATA_SEARCH: &str = include_str!("fixtures/lookup-wikidata-search.json");
const WIKIDATA_ENTITIES: &str = include_str!("fixtures/lookup-wikidata-entities.json");
const WIKIDATA_LABELS: &str = include_str!("fixtures/lookup-wikidata-labels.json");

struct Server {
    base: String,
    seen: Arc<Mutex<Vec<(String, String)>>>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);

        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let log = Arc::clone(&log);

                tokio::spawn(async move {
                    let mut request = String::new();
                    let mut reader = BufReader::new(&mut socket);
                    let mut agent = String::new();

                    reader.read_line(&mut request).await.unwrap();

                    loop {
                        let mut header = String::new();

                        if reader.read_line(&mut header).await.unwrap() == 0 || header == "\r\n" {
                            break;
                        }
                        if let Some(value) = header.to_ascii_lowercase().strip_prefix("user-agent:")
                        {
                            agent = value.trim().to_owned();
                        }
                    }

                    let target = request.split_ascii_whitespace().nth(1).unwrap().to_owned();
                    let body = route(&target);

                    log.lock().unwrap().push((target, agent));

                    let response = format!(
                        "HTTP/1.1 200 fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len(),
                    );

                    socket.write_all(response.as_bytes()).await.unwrap();
                });
            }
        });

        Self { base, seen }
    }

    fn lookup(&self) -> TitleLookup {
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            request_timeout: Duration::from_secs(3),
            ..ClientProfile::default()
        })
        .unwrap();

        TitleLookup::new(
            client,
            LookupEndpoints {
                tvmaze: format!("{}tvmaze/", self.base),
                kitsu: format!("{}kitsu/", self.base),
                jikan: format!("{}jikan/", self.base),
                wikidata: format!("{}wikidata/api.php", self.base),
                commons: "https://commons.example/FilePath/".to_owned(),
            },
        )
    }

    fn targets(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(target, _)| target.clone())
            .collect()
    }
}

fn route(target: &str) -> &'static str {
    if target.starts_with("/tvmaze/search/shows") {
        TVMAZE
    } else if target.starts_with("/kitsu/anime") {
        KITSU
    } else if target.starts_with("/jikan/anime") {
        JIKAN
    } else if target.contains("wbsearchentities") {
        WIKIDATA_SEARCH
    } else if target.contains("props=labels%7Cdescriptions%7Cclaims") {
        WIKIDATA_ENTITIES
    } else if target.contains("wbgetentities") {
        WIKIDATA_LABELS
    } else {
        "{}"
    }
}

#[tokio::test]
async fn tvmaze_strips_markup_and_prefers_the_requested_year() {
    let server = Server::start().await;
    let found = server
        .lookup()
        .search(LookupProvider::TvMaze, "Cowboy Bebop", Some(2021))
        .await
        .unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, "41939");
    assert_eq!(found[0].studio.as_deref(), Some("Netflix"));
    assert_eq!(found[1].year, Some(1998));
    assert_eq!(
        found[1].overview.as_deref(),
        Some(
            "In the year 2071, the crew of the spaceship Bebop travel the solar system & hunt bounties."
        )
    );
    assert_eq!(
        found[1].poster.as_deref(),
        Some("https://static.tvmaze.com/uploads/images/original_untouched/178/446548.jpg")
    );
    assert_eq!(found[1].genres.len(), 4);
    assert_eq!(server.targets(), ["/tvmaze/search/shows?q=Cowboy+Bebop"]);
    assert!(
        server.seen.lock().unwrap()[0].1.starts_with("akaru/"),
        "a generic user agent is sent"
    );
}

#[tokio::test]
async fn kitsu_reads_canonical_titles_and_artwork() {
    let server = Server::start().await;
    let found = server
        .lookup()
        .search(LookupProvider::Kitsu, "bebop", None)
        .await
        .unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "Cowboy Bebop");
    assert_eq!(
        found[0].original_title.as_deref(),
        Some("カウボーイビバップ")
    );
    assert_eq!(found[0].year, Some(1998));
    assert_eq!(found[0].format.as_deref(), Some("TV"));
    assert_eq!(
        found[0].backdrop.as_deref(),
        Some("https://media.kitsu.app/anime/cover_images/1/original.jpg")
    );
    assert_eq!(
        server.targets(),
        ["/kitsu/anime?filter%5Btext%5D=bebop&page%5Blimit%5D=12"]
    );
}

#[tokio::test]
async fn jikan_falls_back_to_the_air_date_and_keeps_studios() {
    let server = Server::start().await;
    let found = server
        .lookup()
        .search(LookupProvider::Jikan, "bebop", Some(1998))
        .await
        .unwrap();

    assert_eq!(found[0].id, "1");
    assert_eq!(found[0].studio.as_deref(), Some("Sunrise"));
    assert_eq!(found[1].title, "Cowboy Bebop: The Movie");
    assert_eq!(
        found[1].original_title.as_deref(),
        Some("Cowboy Bebop: Tengoku no Tobira")
    );
    assert_eq!(found[1].year, Some(2001));
    assert_eq!(found[1].genres, ["Action", "Sci-Fi"]);
}

#[tokio::test]
async fn wikidata_keeps_films_and_series_and_resolves_labels() {
    let server = Server::start().await;
    let found = server
        .lookup()
        .search(LookupProvider::Wikidata, "Avatar", None)
        .await
        .unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, "Q24871");
    assert_eq!(found[0].year, Some(2009));
    assert_eq!(found[0].genres, ["science fiction film"]);
    assert_eq!(found[0].studio.as_deref(), Some("Lightstorm Entertainment"));
    assert_eq!(found[0].format.as_deref(), Some("Film"));
    assert_eq!(
        found[0].poster.as_deref(),
        Some("https://commons.example/FilePath/Avatar-Teaser-Poster.jpg?width=500")
    );
    assert_eq!(found[1].title, "Avatar: The Last Airbender");
    assert_eq!(found[1].year, Some(2005));
    assert_eq!(found[1].format.as_deref(), Some("Series"));
    assert_eq!(server.targets().len(), 3);
}

#[tokio::test]
async fn blank_queries_never_reach_the_network() {
    let server = Server::start().await;
    let found = server
        .lookup()
        .search(LookupProvider::Jikan, "   ", None)
        .await
        .unwrap();

    assert!(found.is_empty());
    assert!(server.targets().is_empty());
}
