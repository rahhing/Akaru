use serde_json::{Map, Value, json};
use url::Url;

const PUBLIC_IMAGE_HOSTS: [&str; 3] = ["anilist.co", "image.tmdb.org", "media.kitsu.app"];
const PUBLIC_LINK_HOSTS: [&str; 1] = ["anilist.co"];
const TEXT_LIMIT: usize = 128;
const BUTTON_LABEL_LIMIT: usize = 32;
const BUTTON_LIMIT: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Playing,
    Listening,
    Watching,
}

impl ActivityKind {
    fn code(self) -> u8 {
        match self {
            Self::Playing => 0,
            Self::Listening => 2,
            Self::Watching => 3,
        }
    }
}

fn public_url(address: &str, hosts: &[&str]) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    let public = hosts
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")));

    (url.scheme() == "https"
        && public
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && url.query().is_none())
    .then_some(url)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusDisplay {
    #[default]
    Name,
    State,
    Details,
}

impl StatusDisplay {
    fn code(self) -> u8 {
        match self {
            Self::Name => 0,
            Self::State => 1,
            Self::Details => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicImage(Url);

impl PublicImage {
    pub fn new(address: &str) -> Option<Self> {
        public_url(address, &PUBLIC_IMAGE_HOSTS).map(Self)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    label: String,
    url: Url,
}

impl Button {
    pub fn new(label: &str, address: &str) -> Option<Self> {
        let label: String = label.trim().chars().take(BUTTON_LABEL_LIMIT).collect();

        (!label.is_empty())
            .then(|| public_url(address, &PUBLIC_LINK_HOSTS))
            .flatten()
            .map(|url| Self { label, url })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub kind: ActivityKind,
    pub details: String,
    pub state: Option<String>,
    pub started_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub image: Option<PublicImage>,
    pub image_text: Option<String>,
    pub buttons: Vec<Button>,
    pub status_display: StatusDisplay,
}

impl Activity {
    pub fn new(kind: ActivityKind, details: impl Into<String>) -> Self {
        Self {
            kind,
            details: details.into(),
            state: None,
            started_at: None,
            ends_at: None,
            image: None,
            image_text: None,
            buttons: Vec::new(),
            status_display: StatusDisplay::Name,
        }
    }

    pub fn payload(&self) -> Value {
        let mut activity = Map::new();

        activity.insert("type".into(), json!(self.kind.code()));
        activity.insert("details".into(), json!(text(&self.details)));

        if self.status_display != StatusDisplay::Name {
            activity.insert(
                "status_display_type".into(),
                json!(self.status_display.code()),
            );
        }

        if let Some(state) = &self.state {
            activity.insert("state".into(), json!(text(state)));
        }

        let mut timestamps = Map::new();

        if let Some(start) = self.started_at {
            timestamps.insert("start".into(), json!(start));
        }

        if let Some(end) = self.ends_at {
            timestamps.insert("end".into(), json!(end));
        }

        if !timestamps.is_empty() {
            activity.insert("timestamps".into(), Value::Object(timestamps));
        }

        if let Some(image) = &self.image {
            let mut assets = Map::new();

            assets.insert("large_image".into(), json!(image.as_str()));

            if let Some(caption) = &self.image_text {
                assets.insert("large_text".into(), json!(text(caption)));
            }

            activity.insert("assets".into(), Value::Object(assets));
        }

        let buttons: Vec<Value> = self
            .buttons
            .iter()
            .take(BUTTON_LIMIT)
            .map(|button| json!({ "label": button.label, "url": button.url.as_str() }))
            .collect();

        if !buttons.is_empty() {
            activity.insert("buttons".into(), Value::Array(buttons));
        }

        Value::Object(activity)
    }
}

fn text(value: &str) -> String {
    let mut text: String = value.trim().chars().take(TEXT_LIMIT).collect();

    while text.chars().count() < 2 {
        text.push(' ');
    }

    text
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Activity, ActivityKind, Button, PublicImage, StatusDisplay};

    #[test]
    fn only_public_catalogue_artwork_is_accepted() {
        assert!(
            PublicImage::new(
                "https://s4.anilist.co/file/anilistcdn/media/anime/cover/large/bx1.jpg"
            )
            .is_some()
        );
        assert!(PublicImage::new("https://image.tmdb.org/t/p/w500/poster.jpg").is_some());
        assert!(PublicImage::new("http://image.tmdb.org/t/p/w500/poster.jpg").is_none());
        assert!(
            PublicImage::new(
                "https://plex.example.org/library/metadata/1/thumb?X-Plex-Token=secret"
            )
            .is_none()
        );
        assert!(PublicImage::new("https://image.tmdb.org/poster.jpg?token=secret").is_none());
        assert!(PublicImage::new("https://notanilist.co/cover.jpg").is_none());
        assert!(PublicImage::new("https://image.tmdb.org/poster.jpg#token=secret").is_none());
        assert!(PublicImage::new("https://user:secret@s4.anilist.co/poster.jpg").is_none());
        assert!(PublicImage::new("https://s4.anilist.co:32400/thumb").is_none());
        assert!(PublicImage::new("https://192.168.1.1/Items/1/Images/Primary").is_none());
    }

    #[test]
    fn a_watching_activity_carries_its_timestamps_and_artwork() {
        let mut activity = Activity::new(ActivityKind::Watching, "Frieren");

        activity.state = Some("Episode 9".into());
        activity.status_display = StatusDisplay::Details;
        activity.started_at = Some(1_000);
        activity.ends_at = Some(2_440);
        activity.image = PublicImage::new("https://s4.anilist.co/cover.jpg");
        activity.image_text = Some("Frieren".into());

        assert_eq!(
            activity.payload(),
            json!({
                "type": 3,
                "details": "Frieren",
                "status_display_type": 2,
                "state": "Episode 9",
                "timestamps": { "start": 1000, "end": 2440 },
                "assets": { "large_image": "https://s4.anilist.co/cover.jpg", "large_text": "Frieren" },
            })
        );
    }

    #[test]
    fn a_reading_activity_links_only_to_anilist() {
        let mut activity = Activity::new(ActivityKind::Playing, "Reading Re:ZERO");

        activity.buttons = [
            Button::new("View on AniList", "https://anilist.co/manga/85737"),
            Button::new("Private", "https://example.org/novel"),
            Button::new("Tracked", "https://anilist.co/manga/1?token=secret"),
            Button::new("  ", "https://anilist.co/manga/2"),
        ]
        .into_iter()
        .flatten()
        .collect();

        assert_eq!(
            activity.payload(),
            json!({
                "type": 0,
                "details": "Reading Re:ZERO",
                "buttons": [{ "label": "View on AniList", "url": "https://anilist.co/manga/85737" }],
            })
        );
    }

    #[test]
    fn texts_fit_discords_length_limits() {
        let long = "x".repeat(300);
        let activity = Activity::new(ActivityKind::Listening, long);
        let short = Activity::new(ActivityKind::Listening, "A");

        assert_eq!(activity.payload()["details"].as_str().unwrap().len(), 128);
        assert_eq!(short.payload()["details"], json!("A "));
    }
}
