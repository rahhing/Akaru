use std::{fmt, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use url::Url;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod client;

const SITES_WITHOUT_OWN_IDS: [&str; 2] = ["Generic", "HTML5MediaEmbed"];

#[derive(Clone, Hash, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct WebLink(String);

impl fmt::Debug for WebLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebLink(..)")
    }
}

impl WebLink {
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        let (scheme, _) = input.split_once("://")?;

        if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
            || input.len() > 16384
            || input.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return None;
        }

        let url = Url::parse(input).ok()?;

        if url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url
                .path()
                .trim_end_matches('/')
                .to_ascii_lowercase()
                .ends_with(".torrent")
        {
            return None;
        }
        Some(Self(url.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn site(&self) -> &str {
        let address = self.0.split_once("://").map_or("", |(_, rest)| rest);
        let host = address.split(['/', '?', '#']).next().unwrap_or_default();

        host.strip_prefix("www.").unwrap_or(host)
    }
}

impl TryFrom<String> for WebLink {
    type Error = WebVideoError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value).ok_or(WebVideoError::Unsupported)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebVideo {
    pub link: WebLink,
    pub id: String,
    pub site: String,
    pub title: String,
    pub uploader: String,
    pub picture: Option<WebLink>,
    pub length: Option<Duration>,
    pub live: bool,
    pub qualities: Vec<WebQuality>,
    pub subtitles: Vec<WebSubtitle>,
}

impl WebVideo {
    pub fn has_own_id(&self) -> bool {
        !SITES_WITHOUT_OWN_IDS.contains(&self.site.as_str())
    }

    pub fn only_listed(&self) -> bool {
        self.qualities.is_empty()
    }

    pub fn quality(&self, choice: &WebChoice) -> Result<&WebQuality, WebVideoError> {
        self.qualities
            .iter()
            .find(|q| &q.choice == choice)
            .ok_or(WebVideoError::QualityMissing)
    }

    pub fn picked(&self, pick: &WebPick) -> Result<&WebQuality, WebVideoError> {
        match pick {
            WebPick::Quality(choice) => self.quality(choice),
            WebPick::UpTo(height) => self
                .qualities
                .get(self.fitting(*height))
                .ok_or(WebVideoError::QualityMissing),
        }
    }

    pub fn fitting(&self, height: u32) -> usize {
        let watched = |quality: &WebQuality| !quality.audio_only;

        self.qualities
            .iter()
            .position(|quality| watched(quality) && quality.height.is_none_or(|own| own <= height))
            .or_else(|| self.qualities.iter().rposition(watched))
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebChoice {
    pub id: String,
    pub format: String,
    pub audio: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebPick {
    Quality(WebChoice),
    UpTo(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebQuality {
    pub choice: WebChoice,
    pub label: String,
    pub height: Option<u32>,
    pub bytes: Option<u64>,
    pub video: WebLink,
    pub audio: Option<WebLink>,
    pub audio_only: bool,
    pub headers: Vec<(String, String)>,
    pub container: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebSubtitle {
    pub language: String,
    pub name: Option<String>,
    pub url: WebLink,
    pub extension: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebList {
    pub title: String,
    pub site: String,
    pub entries: Vec<WebVideo>,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebVideoFound {
    Video(WebVideo),
    List(WebList),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    LookUp {
        url: WebLink,
    },
    Download {
        url: WebLink,
        choice: WebChoice,
        file: PathBuf,
        subtitles: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Downloading,
    Joining,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Progress {
    pub bytes: u64,
    pub total: Option<u64>,
    pub speed: u64,
    pub step: Step,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Done {
    pub file: PathBuf,
    pub bytes: u64,
    pub subtitles: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Video(WebVideo),
    List(WebList),
    Progress(Progress),
    Done(Done),
    Failed { reason: WebVideoError },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebVideoError {
    #[error("The web video helper isn’t installed")]
    HelperMissing,
    #[error("Akaru can’t play web links on this device")]
    NotOnThisDevice,
    #[error("The web video helper couldn’t start")]
    StartFailed,
    #[error("Akaru can’t play links from this site")]
    Unsupported,
    #[error("There are no videos behind this link")]
    NoVideos,
    #[error("This video requires a sign-in")]
    SignIn,
    #[error("This video isn’t available in your country")]
    Country,
    #[error("This video is private or was removed")]
    Removed,
    #[error("Live videos can only be played")]
    LiveOnly,
    #[error("The site didn’t respond")]
    NoAnswer,
    #[error("The site refused this request")]
    Refused,
    #[error("Install FFmpeg to join sound and picture")]
    NoFfmpeg,
    #[error("Couldn’t save the video")]
    Disk,
    #[error("There’s no space left on the drive")]
    DiskFull,
    #[error("The download was cancelled")]
    Cancelled,
    #[error("The video took too long to load")]
    TimedOut,
    #[error("Turn off offline mode to open a web video")]
    Offline,
    #[error("This quality is no longer available")]
    QualityMissing,
    #[error("The web video helper stopped unexpectedly")]
    Stopped,
    #[error("The web video helper sent an invalid reply")]
    InvalidReply,
    #[error("The site returned too much data")]
    TooLarge,
    #[error("Couldn’t join sound and picture")]
    Merge,
}

pub const MAX_LINE: u64 = 2 * 1024 * 1024;

#[derive(Default)]
pub struct Helper {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    program: Option<PathBuf>,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl Helper {
    pub async fn look_up(&self, _: &WebLink) -> Result<WebVideoFound, WebVideoError> {
        Err(WebVideoError::NotOnThisDevice)
    }

    pub async fn download(
        &self,
        _: Request,
        _: impl FnMut(Progress) -> Result<(), WebVideoError>,
    ) -> Result<Done, WebVideoError> {
        Err(WebVideoError::NotOnThisDevice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_has_a_short_message_and_round_trips() {
        use WebVideoError::*;

        for reason in [
            HelperMissing,
            NotOnThisDevice,
            StartFailed,
            Unsupported,
            NoVideos,
            SignIn,
            Country,
            Removed,
            LiveOnly,
            NoAnswer,
            Refused,
            NoFfmpeg,
            Disk,
            DiskFull,
            Cancelled,
            TimedOut,
            Offline,
            QualityMissing,
            Stopped,
            InvalidReply,
            TooLarge,
            Merge,
        ] {
            let event = Event::Failed { reason };
            let encoded = serde_json::to_string(&event).unwrap();
            let decoded = serde_json::from_str::<Event>(&encoded).unwrap();

            assert_eq!(decoded, event);
            assert!((1..80).contains(&reason.to_string().len()));
        }
    }

    fn quality(label: &str, height: Option<u32>, audio_only: bool) -> WebQuality {
        WebQuality {
            choice: WebChoice {
                id: "clip".into(),
                format: label.into(),
                audio: None,
            },
            label: label.into(),
            height,
            bytes: None,
            video: WebLink::parse("https://example.org/clip.mp4").unwrap(),
            audio: None,
            audio_only,
            headers: Vec::new(),
            container: "mp4".into(),
        }
    }

    fn video(qualities: Vec<WebQuality>) -> WebVideo {
        WebVideo {
            link: WebLink::parse("https://example.org/watch?v=1").unwrap(),
            id: "clip".into(),
            site: "Example".into(),
            title: "Clip".into(),
            uploader: String::new(),
            picture: None,
            length: None,
            live: false,
            qualities,
            subtitles: Vec::new(),
        }
    }

    #[test]
    fn the_best_quality_up_to_a_height_is_picked() {
        let clip = video(vec![
            quality("2160p", Some(2160), false),
            quality("1080p", Some(1080), false),
            quality("360p", Some(360), false),
            quality("Audio only", None, true),
        ]);
        let sound = video(vec![quality("Audio only", None, true)]);
        let listed = video(Vec::new());

        for (height, label) in [
            (u32::MAX, "2160p"),
            (1440, "1080p"),
            (1080, "1080p"),
            (720, "360p"),
            (144, "360p"),
        ] {
            assert_eq!(clip.picked(&WebPick::UpTo(height)).unwrap().label, label);
        }

        assert_eq!(sound.fitting(1080), 0);
        assert_eq!(
            clip.picked(&WebPick::Quality(clip.qualities[2].choice.clone())),
            Ok(&clip.qualities[2])
        );
        assert!(listed.only_listed());
        assert_eq!(
            listed.picked(&WebPick::UpTo(1080)),
            Err(WebVideoError::QualityMissing)
        );
    }

    #[test]
    fn only_plain_web_links() {
        let link = WebLink::parse("  HTTPS://EXAMPLE.ORG/watch?v=1  ").unwrap();

        assert_eq!(link.as_str(), "https://example.org/watch?v=1");

        for (address, site) in [
            ("https://www.example.org/watch", "example.org"),
            ("https://example.org?v=1", "example.org"),
            (
                "http://media.example.org:8080/a#b",
                "media.example.org:8080",
            ),
        ] {
            assert_eq!(WebLink::parse(address).unwrap().site(), site);
        }
        for bad in [
            "file:///tmp/test",
            "magnet:?xt=1",
            "https://example.org/a.TORRENT?q=1",
            "http:abc",
            "https://a@b",
            "https://host extra",
        ] {
            assert!(WebLink::parse(bad).is_none());
            assert!(serde_json::from_value::<WebLink>(bad.into()).is_err());
        }
    }
}
