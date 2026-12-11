mod jikan;
mod kitsu;
mod tvmaze;
mod wikidata;

use std::time::Duration;

use akaru_net::{FetchRequest, RedirectMode, ScopedClient, akaru_user_agent};
use scraper::Html;
use serde::de::DeserializeOwned;
use tokio::{
    sync::Mutex,
    time::{Instant, sleep_until},
};
use url::Url;

use crate::MetadataError;

const LIMIT: usize = 12;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum LookupProvider {
    TvMaze,
    Kitsu,
    Jikan,
    Wikidata,
}

impl LookupProvider {
    pub const ALL: [Self; 4] = [Self::TvMaze, Self::Kitsu, Self::Jikan, Self::Wikidata];

    pub const fn name(self) -> &'static str {
        match self {
            Self::TvMaze => "TVmaze",
            Self::Kitsu => "Kitsu",
            Self::Jikan => "MyAnimeList",
            Self::Wikidata => "Wikidata",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::TvMaze => "tvmaze",
            Self::Kitsu => "kitsu",
            Self::Jikan => "mal",
            Self::Wikidata => "wikidata",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.key() == value)
    }

    const fn spacing(self) -> Duration {
        match self {
            Self::TvMaze => Duration::from_millis(500),
            Self::Kitsu => Duration::from_millis(250),
            Self::Jikan => Duration::from_millis(1000),
            Self::Wikidata => Duration::from_millis(200),
        }
    }

    const fn slot(self) -> usize {
        match self {
            Self::TvMaze => 0,
            Self::Kitsu => 1,
            Self::Jikan => 2,
            Self::Wikidata => 3,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookupMatch {
    pub id: String,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub genres: Vec<String>,
    pub studio: Option<String>,
    pub content_rating: Option<String>,
    pub format: Option<String>,
    pub page: Option<String>,
}

#[derive(Clone, Debug)]
pub struct LookupEndpoints {
    pub tvmaze: String,
    pub kitsu: String,
    pub jikan: String,
    pub wikidata: String,
    pub commons: String,
}

impl Default for LookupEndpoints {
    fn default() -> Self {
        Self {
            tvmaze: "https://api.tvmaze.com/".to_owned(),
            kitsu: "https://kitsu.app/api/edge/".to_owned(),
            jikan: "https://api.jikan.moe/v4/".to_owned(),
            wikidata: "https://www.wikidata.org/w/api.php".to_owned(),
            commons: "https://commons.wikimedia.org/wiki/Special:FilePath/".to_owned(),
        }
    }
}

pub struct TitleLookup {
    client: ScopedClient,
    endpoints: LookupEndpoints,
    pacing: [Mutex<Option<Instant>>; 4],
}

impl TitleLookup {
    pub fn new(client: ScopedClient, endpoints: LookupEndpoints) -> Self {
        Self {
            client,
            endpoints,
            pacing: Default::default(),
        }
    }

    pub async fn search(
        &self,
        provider: LookupProvider,
        query: &str,
        year: Option<u16>,
    ) -> Result<Vec<LookupMatch>, MetadataError> {
        let query = query.trim();

        if query.is_empty() {
            return Ok(Vec::new());
        }

        let mut found = match provider {
            LookupProvider::TvMaze => tvmaze::search(self, query).await?,
            LookupProvider::Kitsu => kitsu::search(self, query).await?,
            LookupProvider::Jikan => jikan::search(self, query).await?,
            LookupProvider::Wikidata => wikidata::search(self, query).await?,
        };

        if let Some(year) = year {
            found.sort_by_key(|found| found.year.map_or(u16::MAX, |other| other.abs_diff(year)));
        }

        found.truncate(LIMIT);

        Ok(found)
    }

    pub async fn tvmaze_artwork(
        &self,
        id: u64,
        landscape: bool,
    ) -> Result<Vec<String>, MetadataError> {
        tvmaze::artwork(self, id, landscape).await
    }

    async fn fetch<T: DeserializeOwned>(
        &self,
        provider: LookupProvider,
        url: Url,
        accept: &str,
    ) -> Result<T, MetadataError> {
        self.pace(provider).await;

        let mut request = FetchRequest::get(url.to_string());

        request.redirect = RedirectMode::Error;
        request.headers.extend([
            ("user-agent".to_owned(), akaru_user_agent()),
            ("accept".to_owned(), accept.to_owned()),
        ]);

        let response = self.client.fetch(request).await?;

        if !response.is_success() {
            return Err(MetadataError::Status(response.status));
        }

        Ok(serde_json::from_slice(&response.body)?)
    }

    async fn pace(&self, provider: LookupProvider) {
        let mut next = self.pacing[provider.slot()].lock().await;

        if let Some(at) = *next {
            sleep_until(at).await;
        }

        *next = Some(Instant::now() + provider.spacing());
    }
}

fn plain(text: Option<String>) -> Option<String> {
    let text = text?;
    let text = if text.contains('<') || text.contains('&') {
        Html::parse_fragment(&text)
            .root_element()
            .text()
            .collect::<String>()
    } else {
        text
    };
    let text = text.trim();

    (!text.is_empty()).then(|| text.to_owned())
}

fn year(date: Option<&str>) -> Option<u16> {
    let digits = date?.trim().trim_start_matches('+');

    digits
        .get(..4)
        .and_then(|year| year.parse::<u16>().ok())
        .filter(|year| *year > 1800)
}

fn text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}
