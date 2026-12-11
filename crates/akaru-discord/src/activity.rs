use serde_json::{Map, Value, json};
use url::Url;

const PUBLIC_IMAGE_HOSTS: [&str; 3] = ["anilist.co", "image.tmdb.org", "media.kitsu.app"];
const TEXT_LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Listening,
    Watching,
}

impl ActivityKind {
    fn code(self) -> u8 {
        match self {
            Self::Listening => 2,
            Self::Watching => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicImage(Url);

impl PublicImage {
    pub fn new(address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;
        let host = url.host_str()?;
        let public = PUBLIC_IMAGE_HOSTS
            .iter()
            .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")));

        (url.scheme() == "https" && public && url.username().is_empty() && url.query().is_none())
            .then_some(Self(url))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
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
        }
    }

    pub fn payload(&self) -> Value {
        let mut activity = Map::new();

        activity.insert("type".into(), json!(self.kind.code()));
        activity.insert("details".into(), json!(text(&self.details)));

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

    use super::{Activity, ActivityKind, PublicImage};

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
    }

    #[test]
    fn a_watching_activity_carries_its_timestamps_and_artwork() {
        let mut activity = Activity::new(ActivityKind::Watching, "Frieren");

        activity.state = Some("Episode 9".into());
        activity.started_at = Some(1_000);
        activity.ends_at = Some(2_440);
        activity.image = PublicImage::new("https://s4.anilist.co/cover.jpg");
        activity.image_text = Some("Frieren".into());

        assert_eq!(
            activity.payload(),
            json!({
                "type": 3,
                "details": "Frieren",
                "state": "Episode 9",
                "timestamps": { "start": 1000, "end": 2440 },
                "assets": { "large_image": "https://s4.anilist.co/cover.jpg", "large_text": "Frieren" },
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
