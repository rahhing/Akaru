use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    App, DownloadError, DownloadsTab, EnqueueOutcome, WebChoice, WebLink, WebList, WebPlayback,
    WebQuality, WebVideo, WebVideoError, WebVideoFound, web_video_download_key,
};
use slint::{ComponentHandle, Image, TimerMode};

use super::{
    DEBOUNCE, DETAILS_KEY, OPEN_KEY, Spotlight,
    choice::{Act, Choice, Group, Shape, Tool},
    travel::{Spot, Way},
};
use crate::{
    SpotlightData, SpotlightLink,
    artwork::Kind,
    latest::Latest,
    navigation::{Page, PlayRequest},
    pages::{player::format_time, search::view},
    text,
};

const QUALITY_KEY: &str = "← →";
const HEIGHTS: [u32; 3] = [1080, 1440, 2160];

enum Answer {
    Found(WebVideoFound),
    Refused(WebLink, WebVideoError),
}

#[derive(Default)]
pub struct Links {
    asked: Cell<bool>,
    answer: RefCell<Option<Answer>>,
    lookup: Latest,
    quality: Cell<usize>,
    wanted: Cell<Option<u32>>,
}

struct Saving {
    added: usize,
    known: usize,
    refused: Option<DownloadError>,
}

impl Links {
    pub fn open(&self) -> bool {
        self.asked.get()
    }

    pub fn clear(&self) {
        self.lookup.cancel();
        self.asked.set(false);
        self.answer.take();
    }

    fn with<T>(&self, act: impl FnOnce(&WebVideoFound) -> T) -> Option<T> {
        match &*self.answer.borrow() {
            Some(Answer::Found(found)) => Some(act(found)),
            _ => None,
        }
    }
}

impl Saving {
    fn of(results: impl IntoIterator<Item = Result<EnqueueOutcome, DownloadError>>) -> Self {
        let mut saving = Self {
            added: 0,
            known: 0,
            refused: None,
        };

        for result in results {
            match result {
                Ok(EnqueueOutcome::Enqueued(_)) => saving.added += 1,
                Ok(EnqueueOutcome::Deduplicated { .. }) => saving.known += 1,
                Err(error) => {
                    saving.refused.get_or_insert(error);
                }
            }
        }
        saving
    }

    fn message(&self) -> String {
        match (self.added, self.known, &self.refused) {
            (0, 0, Some(error)) => text::explain(error),
            (0, _, _) => "Already in Downloads".to_owned(),
            (1, _, _) => "Added to Downloads".to_owned(),
            (added, _, _) => format!("Added {added} videos to Downloads"),
        }
    }
}

pub fn web_link(text: &str) -> Option<WebLink> {
    WebLink::parse(text).or_else(|| {
        let (host, path) = text.split_once('/')?;
        let (name, ending) = host.rsplit_once('.')?;

        let named = !name.is_empty()
            && !name.starts_with('.')
            && ending.len() > 1
            && ending.bytes().all(|letter| letter.is_ascii_alphabetic());

        if named && !path.is_empty() {
            WebLink::parse(&format!("https://{text}"))
        } else {
            None
        }
    })
}

fn site(link: &WebLink) -> String {
    let address = link.as_str();
    let host = address
        .split_once("://")
        .map_or(address, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();

    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

fn facts(parts: impl IntoIterator<Item = String>) -> String {
    let parts = parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();

    parts.join(" · ")
}

fn length(video: &WebVideo) -> String {
    match video.length {
        _ if video.live => "Live".to_owned(),
        Some(length) => format_time(Duration::from_secs(length.as_secs())),
        None => String::new(),
    }
}

fn extent(list: &WebList) -> String {
    let shown = list.entries.len();

    match list.count {
        1 => "1 video".to_owned(),
        count if shown < count => format!("First {shown} of {count} videos"),
        count => format!("{count} videos"),
    }
}

fn fitting(video: &WebVideo, height: u32) -> usize {
    let watched = |quality: &WebQuality| !quality.audio_only;

    video
        .qualities
        .iter()
        .position(|quality| watched(quality) && quality.height.is_none_or(|own| own <= height))
        .or_else(|| video.qualities.iter().rposition(watched))
        .unwrap_or_default()
}

fn asks_again(error: WebVideoError) -> bool {
    matches!(
        error,
        WebVideoError::NoAnswer
            | WebVideoError::TimedOut
            | WebVideoError::Refused
            | WebVideoError::Stopped
            | WebVideoError::StartFailed
            | WebVideoError::InvalidReply
            | WebVideoError::Offline
    )
}

fn saved(app: &App, video: &WebVideo) -> bool {
    app.local_copy_by_key(&web_video_download_key(video))
        .is_some()
}

impl Spotlight {
    pub(super) fn look_up(self: &Rc<Self>, data: &SpotlightData<'_>, text: &str) {
        let Some(link) = web_link(text) else {
            self.list(data, Vec::new(), "Paste a web link after /link.");
            return;
        };

        self.links.asked.set(true);
        self.list(data, Vec::new(), "");
        data.set_link(SpotlightLink {
            title: "Looking up the link".into(),
            source: site(&link).into(),
            waiting: true,
            ..Default::default()
        });
        data.set_linked(true);

        let weak = Rc::downgrade(self);

        self.timer.start(TimerMode::SingleShot, DEBOUNCE, move || {
            if let Some(this) = weak.upgrade() {
                this.fetch(link.clone());
            }
        });
    }

    fn fetch(self: &Rc<Self>, link: WebLink) {
        let app = self.ctx.app.clone();
        let asked = link.clone();
        let weak = Rc::downgrade(self);

        self.links.lookup.run(
            &self.ctx,
            async move { app.look_up_web_video(&asked).await },
            move |found| {
                let Some(this) = weak.upgrade() else { return };

                this.data(|_, data| match found {
                    Ok(found) => this.show_found(data, found),
                    Err(error) => this.show_refused(data, link, error),
                });
            },
        );
    }

    fn show_refused(&self, data: &SpotlightData<'_>, link: WebLink, error: WebVideoError) {
        data.set_linked(false);
        data.set_status(text::explain(&error).into());
        self.links
            .answer
            .replace(Some(Answer::Refused(link, error)));
        self.begin(data, None);
    }

    fn show_found(&self, data: &SpotlightData<'_>, found: WebVideoFound) {
        let groups = match &found {
            WebVideoFound::Video(video) => {
                self.links.quality.set(fitting(video, self.height()));
                Vec::new()
            }
            WebVideoFound::List(list) => {
                let rows = list
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(index, video)| {
                        Choice::new(video.title.clone(), "play", Act::PlayLink(Some(index)))
                            .detail(length(video))
                    })
                    .collect();

                vec![Group::new("", Shape::Rows, rows)]
            }
        };

        self.links.answer.replace(Some(Answer::Found(found)));
        self.show_card(data);
        self.show_groups(groups);
        self.begin(data, None);
    }

    fn show_card(&self, data: &SpotlightData<'_>) {
        let card = self.links.with(|found| match found {
            WebVideoFound::Video(video) => self.video_card(video),
            WebVideoFound::List(list) => self.list_card(list),
        });

        if let Some(card) = card {
            data.set_link(card);
            data.set_linked(true);
        }
    }

    fn picture(&self, video: Option<&WebVideo>) -> (Image, String) {
        let url = video
            .and_then(|video| video.picture.as_ref())
            .map(|picture| picture.as_str().to_owned())
            .unwrap_or_default();

        (self.ctx.cards.artwork.image(&url, Kind::Still), url)
    }

    fn video_card(&self, video: &WebVideo) -> SpotlightLink {
        let (picture, picture_url) = self.picture(Some(video));
        let kept = saved(&self.ctx.app, video);
        let quality = self.links.quality.get();
        let aside = if kept {
            "In Downloads".to_owned()
        } else {
            video
                .qualities
                .get(quality)
                .and_then(|quality| quality.bytes)
                .map(text::size)
                .unwrap_or_default()
        };

        SpotlightLink {
            title: video.title.as_str().into(),
            source: facts([site(&video.link), video.uploader.clone(), aside]).into(),
            length: length(video).into(),
            picture,
            picture_url: picture_url.into(),
            qualities: if kept || video.qualities.len() < 2 {
                Default::default()
            } else {
                view::texts(video.qualities.iter().map(|quality| quality.label.as_str()))
            },
            quality: quality as i32,
            waiting: false,
        }
    }

    fn list_card(&self, list: &WebList) -> SpotlightLink {
        let (picture, picture_url) = self.picture(list.entries.first());
        let home = list
            .entries
            .first()
            .map(|video| site(&video.link))
            .unwrap_or_default();

        SpotlightLink {
            title: list.title.as_str().into(),
            source: facts([home, extent(list)]).into(),
            picture,
            picture_url: picture_url.into(),
            ..Default::default()
        }
    }

    fn height(&self) -> u32 {
        self.links.wanted.get().unwrap_or_else(|| {
            let window = self
                .ctx
                .ui
                .upgrade()
                .map_or(0, |ui| ui.window().size().height);

            HEIGHTS
                .into_iter()
                .find(|height| *height >= window)
                .unwrap_or(u32::MAX)
        })
    }

    pub(super) fn link_tools(&self) -> Vec<Tool> {
        match &*self.links.answer.borrow() {
            Some(Answer::Found(WebVideoFound::Video(video))) => {
                let mut tools = vec![Tool::near("Play", OPEN_KEY, Act::PlayLink(None))];

                if saved(&self.ctx.app, video) {
                    tools.push(Tool::near(
                        "Show in Downloads",
                        DETAILS_KEY,
                        Act::Open(Page::Downloads(DownloadsTab::Saved)),
                    ));
                    return tools;
                }
                if !video.live {
                    tools.push(Tool::near("Download", DETAILS_KEY, Act::SaveLink(None)));
                }
                if video.qualities.len() > 1 {
                    tools.push(Tool::aside("Quality", QUALITY_KEY, Act::NextQuality));
                }
                tools
            }
            Some(Answer::Found(WebVideoFound::List(_))) => vec![
                Tool::near("Play the first", OPEN_KEY, Act::PlayLink(None)),
                Tool::near("Download all", DETAILS_KEY, Act::SaveLink(None)),
            ],
            Some(Answer::Refused(link, error)) => {
                let browse = Act::Browse(link.as_str().to_owned());

                if asks_again(*error) {
                    vec![
                        Tool::near("Try again", OPEN_KEY, Act::Retry),
                        Tool::near("Open in browser", DETAILS_KEY, browse),
                    ]
                } else {
                    vec![Tool::near("Open in browser", OPEN_KEY, browse)]
                }
            }
            None => Vec::new(),
        }
    }

    pub(super) fn turn_quality(&self, data: &SpotlightData<'_>, way: Way) -> bool {
        let count = self
            .links
            .with(|found| match found {
                WebVideoFound::Video(video) if !saved(&self.ctx.app, video) => {
                    video.qualities.len()
                }
                _ => 0,
            })
            .unwrap_or_default();
        let current = self.links.quality.get();

        let next = match way {
            Way::Left => current.saturating_sub(1),
            Way::Right => (current + 1).min(count.saturating_sub(1)),
            Way::Up | Way::Down => return false,
        };

        if count < 2 {
            return false;
        }

        self.pick_quality(data, next);
        true
    }

    pub(super) fn next_quality(&self, data: &SpotlightData<'_>) {
        let count = self
            .links
            .with(|found| match found {
                WebVideoFound::Video(video) => video.qualities.len(),
                WebVideoFound::List(_) => 0,
            })
            .unwrap_or_default();

        self.pick_quality(data, (self.links.quality.get() + 1) % count.max(1));
    }

    pub(super) fn pick_quality(&self, data: &SpotlightData<'_>, index: usize) {
        let height = self.links.with(|found| match found {
            WebVideoFound::Video(video) => video
                .qualities
                .get(index)
                .filter(|quality| !quality.audio_only)
                .and_then(|quality| quality.height),
            WebVideoFound::List(_) => None,
        });

        self.links.quality.set(index);
        if let Some(height) = height.flatten() {
            self.links.wanted.set(Some(height));
        }
        self.show_card(data);
        self.stand(data, Spot::Card);
        self.show_tools(data);
    }

    fn chosen(&self, index: Option<usize>) -> Vec<(WebVideo, WebChoice)> {
        let height = self.height();
        let with_choice = |video: &WebVideo, quality: usize| {
            let quality = video.qualities.get(quality)?;

            Some((video.clone(), quality.choice.clone()))
        };

        self.links
            .with(|found| match (found, index) {
                (WebVideoFound::Video(video), _) => with_choice(video, self.links.quality.get())
                    .into_iter()
                    .collect(),
                (WebVideoFound::List(list), Some(index)) => list
                    .entries
                    .get(index)
                    .and_then(|video| with_choice(video, fitting(video, height)))
                    .into_iter()
                    .collect(),
                (WebVideoFound::List(list), None) => list
                    .entries
                    .iter()
                    .filter_map(|video| with_choice(video, fitting(video, height)))
                    .collect(),
            })
            .unwrap_or_default()
    }

    pub(super) fn play_link(&self, index: Option<usize>) {
        let Some((video, choice)) = self.chosen(index).into_iter().next() else {
            return;
        };

        let request = if saved(&self.ctx.app, &video) {
            PlayRequest::SavedWebVideo(web_video_download_key(&video))
        } else {
            PlayRequest::WebVideo(Box::new(WebPlayback { video, choice }))
        };

        self.close();
        self.ctx.open(Page::Player(request));
    }

    pub(super) fn save_link(&self, index: Option<usize>) {
        let videos = self
            .chosen(index)
            .into_iter()
            .filter(|(video, _)| !video.live)
            .collect::<Vec<_>>();

        if videos.is_empty() {
            return;
        }

        let app = self.ctx.app.clone();
        let ctx = self.ctx.clone();

        self.close();
        self.ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    Saving::of(
                        videos
                            .iter()
                            .map(|(video, choice)| app.download_web_video(video, choice)),
                    )
                })
                .await
            },
            move |saving| {
                if let Ok(saving) = saving {
                    ctx.toast(&saving.message());
                }
            },
        );
    }

    pub(super) fn link_picture(&self, url: &str, image: &Image) {
        self.data(|_, data| {
            let mut link = data.get_link();

            if data.get_linked() && link.picture_url == url && link.picture.size().width == 0 {
                link.picture = image.clone();
                data.set_link(link);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            link: WebLink::parse("https://www.example.org/watch?v=1").unwrap(),
            id: "clip".into(),
            site: "Example".into(),
            title: "Clip".into(),
            uploader: String::new(),
            picture: None,
            length: Some(Duration::from_millis(872_400)),
            live: false,
            qualities,
            subtitles: Vec::new(),
        }
    }

    #[test]
    fn links_are_told_from_titles() {
        for link in [
            "https://example.org/watch?v=1",
            "http://example.org",
            "example.org/watch",
            "www.example.co.uk/a",
        ] {
            assert!(web_link(link).is_some(), "{link}");
        }
        for title in [
            "Fate/Zero",
            ".hack//Sign",
            "Dr. Stone",
            "example.org",
            "Vol.2/3",
            "A.I.C.O. Incarnation",
            "https://example.org/a.torrent",
            "magnet:?xt=urn:btih:example",
            "",
        ] {
            assert!(web_link(title).is_none(), "{title}");
        }
    }

    #[test]
    fn the_first_quality_fits_the_window() {
        let clip = video(vec![
            quality("2160p", Some(2160), false),
            quality("1080p", Some(1080), false),
            quality("360p", Some(360), false),
            quality("Audio only", None, true),
        ]);
        let sound = video(vec![quality("Audio only", None, true)]);

        for (height, index) in [(u32::MAX, 0), (1440, 1), (1080, 1), (720, 2), (144, 2)] {
            assert_eq!(fitting(&clip, height), index, "{height}");
        }

        assert_eq!(fitting(&sound, 1080), 0);
    }

    #[test]
    fn a_card_names_the_site_and_the_length() {
        let mut clip = video(Vec::new());

        assert_eq!(site(&clip.link), "example.org");
        assert_eq!(length(&clip), "14:32");
        assert_eq!(facts(["a".into(), String::new(), "b".into()]), "a · b");

        clip.live = true;

        assert_eq!(length(&clip), "Live");
    }

    #[test]
    fn a_long_list_says_how_much_of_it_is_shown() {
        for (shown, count, words) in [
            (1, 1, "1 video"),
            (2, 2, "2 videos"),
            (2, 214, "First 2 of 214 videos"),
        ] {
            let list = WebList {
                title: "Clips".into(),
                site: "Example".into(),
                entries: vec![video(Vec::new()); shown],
                count,
            };

            assert_eq!(extent(&list), words);
        }
    }

    #[test]
    fn one_line_says_what_was_saved() {
        let refused = || Err(DownloadError::WebVideo(WebVideoError::Offline));

        assert_eq!(
            Saving::of([refused()]).message(),
            text::explain(&WebVideoError::Offline)
        );
        for (added, known, message) in [
            (0, 1, "Already in Downloads"),
            (1, 0, "Added to Downloads"),
            (12, 3, "Added 12 videos to Downloads"),
        ] {
            let saving = Saving {
                added,
                known,
                refused: None,
            };

            assert_eq!(saving.message(), message);
        }
    }
}
