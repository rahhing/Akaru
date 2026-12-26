use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{TitleKey, TitleKind, TitlePresentation};
use akaru_player::{
    PlayerCommand, PlayerSnapshot, SeekMode, SeekTarget, markers::SeekSegment,
    snapshot::VideoParams, tracks::Track,
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tokio::task::AbortHandle;

use super::{PlayerController, clock, picture, shelf::Told, statistics::joined};
use crate::{PlayerChapter, TitlePersonRow, VideoData, navigation::Page, pages::title, text};

const GENRES: usize = 3;
const INTO_A_CHAPTER: Duration = Duration::from_secs(4);
const LONGEST_WAIT: Duration = Duration::from_secs(8);
const MINUTE: u64 = 60;
const SHORTEST_WITH_SCENES: Duration = Duration::from_secs(10 * MINUTE);
const BETWEEN_SCENES: u64 = 8 * MINUTE;
const FEWEST_SCENES: u64 = 6;
const MOST_SCENES: u64 = 14;

type Makings = (Arc<[Track]>, Option<VideoParams>);

#[derive(Default)]
pub(super) struct About {
    beside: Cell<bool>,
    listed: RefCell<Option<Listed>>,
    related: Related,
    chapters: Chapters,
    makings: RefCell<Option<Makings>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    status: String,
    watched: Option<u32>,
}

#[derive(Default)]
struct Related {
    title: RefCell<Option<TitleKey>>,
    destinations: RefCell<Vec<TitleKey>>,
    rows: RefCell<Rc<VecModel<TitlePersonRow>>>,
    task: RefCell<Option<AbortHandle>>,
}

#[derive(Default)]
struct Chapters {
    spans: RefCell<Vec<Span>>,
    rows: RefCell<Rc<VecModel<PlayerChapter>>>,
    seen: Cell<(usize, usize)>,
    are_scenes: Cell<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Span {
    start: Duration,
    pictured_at: Duration,
    name: String,
    time: String,
    picture: Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Search {
    Open,
    Since(Instant),
    Over,
}

impl Listed {
    fn read(presentation: &TitlePresentation) -> Option<Self> {
        Some(Self {
            status: presentation.list_status.clone()?,
            watched: presentation.tracked_progress,
        })
    }

    fn line(&self, episodes: u32) -> String {
        let count = self
            .watched
            .filter(|watched| episodes > 1 && (1..episodes).contains(watched))
            .map(|watched| format!("{watched} of {episodes}"));

        joined([
            Some("On your list".to_owned()),
            Some(self.status.clone()),
            count,
        ])
    }
}

impl Span {
    fn chapters(segments: &[SeekSegment]) -> Vec<Self> {
        if segments.len() < 2 {
            return Vec::new();
        }

        segments
            .iter()
            .zip(1..)
            .map(|(segment, number)| Self {
                start: segment.start,
                pictured_at: segment.start
                    + INTO_A_CHAPTER.min(segment.end.saturating_sub(segment.start) / 2),
                name: segment
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .map_or_else(|| format!("Chapter {number}"), str::to_owned),
                time: clock::short_time(segment.start),
                picture: Search::Open,
            })
            .collect()
    }

    fn scenes(duration: Duration) -> Vec<Self> {
        if duration < SHORTEST_WITH_SCENES {
            return Vec::new();
        }

        let length = duration.as_secs();
        let count = (length / BETWEEN_SCENES).clamp(FEWEST_SCENES, MOST_SCENES);

        (1..=count)
            .map(|number| {
                let start = Duration::from_secs(length * number / (count + 1) / MINUTE * MINUTE);

                Self {
                    start,
                    pictured_at: start,
                    name: clock::short_time(start),
                    time: String::new(),
                    picture: Search::Open,
                }
            })
            .collect()
    }
}

impl About {
    pub(super) fn is_beside(&self) -> bool {
        self.beside.get()
    }

    pub(super) fn leave(&self) {
        if let Some(task) = self.related.task.take() {
            task.abort();
        }
    }

    pub(super) fn artwork(&self, url: &str, image: &Image) {
        let rows = self.related.rows.borrow().clone();

        for index in 0..rows.row_count() {
            if let Some(mut row) = rows.row_data(index).filter(|row| row.portrait_url == url) {
                row.portrait = image.clone();
                rows.set_row_data(index, row);
            }
        }
    }

    pub(super) fn hear(&self, presentation: Option<&TitlePresentation>) {
        self.listed.replace(presentation.and_then(Listed::read));
    }
}

fn place_and_facts(told: &Told) -> (String, String) {
    let genres = told
        .genres
        .iter()
        .take(GENRES)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let length = told
        .length
        .map(|length| length.as_secs() / MINUTE)
        .filter(|minutes| *minutes > 0)
        .map(text::length);
    let facts = |length| {
        joined([
            (told.year > 0).then(|| told.year.to_string()),
            length,
            told.score.map(text::score_text),
            Some(genres),
        ])
    };

    match told.place.clone() {
        Some(place) => (joined([Some(place), length]), facts(None)),
        None => (facts(length), String::new()),
    }
}

impl PlayerController {
    pub(super) fn lie_open(&self, open: bool) {
        self.about.beside.set(open);

        let Some(ui) = self.ctx.ui.upgrade().filter(|_| open) else {
            self.shelf.keep_beside(false);
            return;
        };
        let data = ui.global::<VideoData>();

        self.shelf.keep_beside(self.has_episodes());
        self.ask_for_shelf();

        if self.has_episodes() {
            self.follow_downloads();
            self.list_episodes(&data, None);
        } else {
            self.forget_episodes(&data);
        }

        if self.about.related.title.borrow().is_some()
            && *self.about.related.title.borrow() != self.playing_title()
        {
            self.about.leave();
            self.about.related.title.take();
            self.show_related(&data, Vec::new(), Vec::new());
        }

        if self.shelf.is_asking() {
            self.describe_title(&data);
        } else {
            self.tell_about_title(&data);
        }
    }

    pub(super) fn tell_about_title(&self, data: &VideoData<'_>) {
        if self.about.is_beside() {
            self.ask_for_cast(data);
        }

        self.describe_title(data);
    }

    pub(super) fn forget_title(&self, data: &VideoData<'_>) {
        self.about.makings.take();
        self.about.chapters.spans.take();
        data.set_about_line(SharedString::new());
        data.set_about_facts(SharedString::new());
        data.set_about_story(SharedString::new());
        data.set_about_list(SharedString::new());
        data.set_chapters(ModelRc::default());
        data.set_chapter(-1);
        data.set_makings(ModelRc::default());
    }

    pub(super) fn describe_title(&self, data: &VideoData<'_>) {
        if !self.about.is_beside() {
            return;
        }

        let told = self.tell_of_title();
        let episodes = told
            .as_ref()
            .filter(|told| told.kind != TitleKind::Movie)
            .map_or(0, |told| told.episodes);
        let listed = self
            .about
            .listed
            .borrow()
            .as_ref()
            .map(|listed| listed.line(episodes))
            .unwrap_or_default();

        let story = told
            .as_ref()
            .map(|told| text::one_paragraph(&told.story))
            .unwrap_or_default();

        let (place, facts) = told.as_ref().map(place_and_facts).unwrap_or_default();

        data.set_about_line(place.into());
        data.set_about_facts(facts.into());
        data.set_about_story(story.into());
        data.set_about_list(listed.into());
    }

    pub(super) fn follow_makings(&self, data: &VideoData<'_>, snapshot: &PlayerSnapshot) {
        let shown = self
            .about
            .makings
            .borrow()
            .as_ref()
            .is_some_and(|(tracks, video)| {
                Arc::ptr_eq(tracks, &snapshot.tracks) && *video == snapshot.video
            });

        if shown || !self.about.is_beside() {
            return;
        }

        self.about
            .makings
            .replace(Some((Arc::clone(&snapshot.tracks), snapshot.video.clone())));
        self.show_makings(data, snapshot);
    }

    pub(super) fn look_further(&self) {
        let Some(title) = self.playing_title().filter(|_| self.about.is_beside()) else {
            return;
        };

        if self.about.related.title.replace(Some(title.clone())) == Some(title.clone()) {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        self.about.related.task.replace(Some(self.ctx.spawn(
            async move { app.watch_order(&title).await },
            move |order| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };

                controller.about.related.task.take();

                if order.is_none() {
                    controller.about.related.title.take();
                }

                let (destinations, rows) = title::related(&controller.ctx.cards, order);

                controller.show_related(&ui.global::<VideoData>(), destinations, rows);
            },
        )));
    }

    fn show_related(
        &self,
        data: &VideoData<'_>,
        destinations: Vec<TitleKey>,
        rows: Vec<TitlePersonRow>,
    ) {
        let model = Rc::new(VecModel::from(rows));

        self.about.related.destinations.replace(destinations);
        self.about.related.rows.replace(model.clone());
        data.set_related(ModelRc::from(model));
    }

    pub(super) fn open_related(&self, index: i32) {
        let destination = usize::try_from(index)
            .ok()
            .and_then(|index| self.about.related.destinations.borrow().get(index).cloned());

        if let Some(key) = destination {
            self.ctx.open(Page::title(key));
        }
    }

    pub(super) fn list_chapters(&self, data: &VideoData<'_>, snapshot: &PlayerSnapshot) {
        self.show_spans(data, Span::chapters(&snapshot.segments), false);
    }

    fn offer_scenes(&self, data: &VideoData<'_>, pictured: bool) {
        let chapters = &self.about.chapters;

        if chapters.are_scenes.get() {
            if !pictured || data.get_episodes().row_count() > 0 {
                self.show_spans(data, Vec::new(), false);
            }

            return;
        }

        if !pictured
            || !chapters.spans.borrow().is_empty()
            || data.get_episodes().row_count() > 0
            || self.shelf.is_asking()
        {
            return;
        }

        let scenes = self
            .session
            .snapshot()
            .duration
            .map(Span::scenes)
            .unwrap_or_default();

        if !scenes.is_empty() {
            self.show_spans(data, scenes, true);
        }
    }

    fn show_spans(&self, data: &VideoData<'_>, spans: Vec<Span>, are_scenes: bool) {
        let rows = spans
            .iter()
            .map(|span| PlayerChapter {
                name: span.name.as_str().into(),
                time: span.time.as_str().into(),
                art: Image::default(),
            })
            .collect::<Vec<_>>();
        let model = Rc::new(VecModel::from(rows));

        self.about.chapters.spans.replace(spans);
        self.about.chapters.rows.replace(model.clone());
        self.about.chapters.are_scenes.set(are_scenes);
        data.set_chapter(-1);
        data.set_chapters_are_scenes(are_scenes);
        data.set_chapters(ModelRc::from(model));
    }

    pub(super) fn follow_chapters(&self, data: &VideoData<'_>, position: Duration) {
        let spans = self.about.chapters.spans.borrow();

        if spans.is_empty() {
            return;
        }

        let current = spans
            .partition_point(|span| span.start <= position)
            .checked_sub(1)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1);

        data.set_chapter(current);
    }

    pub(super) fn see_chapters(&self, first: i32, count: i32) {
        self.about.chapters.seen.set((
            usize::try_from(first).unwrap_or_default(),
            usize::try_from(count).unwrap_or_default(),
        ));
    }

    pub(super) fn play_chapter(&self, index: i32) {
        let start = usize::try_from(index)
            .ok()
            .and_then(|index| Some(self.about.chapters.spans.borrow().get(index)?.start));

        if let Some(start) = start {
            self.send(PlayerCommand::Seek {
                target: SeekTarget::Absolute(start),
                mode: SeekMode::Exact,
            });
        }
    }

    pub(super) fn picture_chapters(&self) {
        if !self.about.is_beside() || self.preview_timer.running() {
            return;
        }

        let previews = self.previews.borrow();
        let previews = previews.as_ref().filter(|previews| previews.has_stills());

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            data.set_chapters_pictured(previews.is_some());
            self.offer_scenes(&data, previews.is_some());
        }

        let Some(previews) = previews else {
            return;
        };
        let mut spans = self.about.chapters.spans.borrow_mut();
        let (first, count) = self.about.chapters.seen.get();

        let missing = spans
            .iter_mut()
            .enumerate()
            .skip(first)
            .take(count)
            .find(|(_, span)| span.picture != Search::Over);
        let Some((index, span)) = missing else {
            return;
        };

        if let Some(frame) = previews.still_at(span.pictured_at) {
            let rows = self.about.chapters.rows.borrow().clone();

            span.picture = Search::Over;

            if let Some(mut row) = rows.row_data(index) {
                row.art = picture(&frame);
                rows.set_row_data(index, row);
            }

            return;
        }

        match span.picture {
            Search::Open => span.picture = Search::Since(Instant::now()),
            Search::Since(since) if since.elapsed() > LONGEST_WAIT => span.picture = Search::Over,
            Search::Since(_) | Search::Over => {}
        }
    }
}

pub(super) fn shows_the_next_second(data: &VideoData<'_>, snapshot: &PlayerSnapshot) -> bool {
    const SHORT: Duration = Duration::from_secs(300);

    let steady = !snapshot.paused && snapshot.duration.is_some_and(|duration| duration > SHORT);

    !steady || data.get_time_elapsed() != clock::short_time(snapshot.position)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told() -> Told {
        Told {
            kind: TitleKind::Movie,
            place: None,
            year: 2024,
            length: Some(Duration::from_secs(6_015)),
            score: Some(87),
            genres: ["Adventure", "Drama", "Mystery", "Sea"]
                .map(str::to_owned)
                .to_vec(),
            story: String::new(),
            episodes: 0,
        }
    }

    #[test]
    fn a_film_says_its_year_length_score_and_first_genres() {
        let (line, facts) = place_and_facts(&told());

        assert_eq!(line, "2024 · 1h 40m · 8.7 · Adventure, Drama, Mystery");
        assert!(facts.is_empty());
    }

    #[test]
    fn what_is_not_known_leaves_no_gap() {
        let bare = Told {
            place: Some("Episode 3".to_owned()),
            year: 0,
            length: None,
            score: None,
            genres: Vec::new(),
            ..told()
        };

        let words = |line: &str, facts: &str| (line.to_owned(), facts.to_owned());

        assert_eq!(place_and_facts(&bare), words("Episode 3", ""));
        assert_eq!(
            place_and_facts(&Told {
                place: Some("Season 2 · Episode 3".to_owned()),
                length: Some(Duration::from_secs(1_440)),
                ..told()
            }),
            words(
                "Season 2 · Episode 3 · 24m",
                "2024 · 8.7 · Adventure, Drama, Mystery"
            )
        );
        assert_eq!(
            place_and_facts(&Told {
                place: None,
                ..bare
            }),
            words("", "")
        );
    }

    #[test]
    fn the_list_says_how_far_a_show_was_watched() {
        let listed = Listed {
            status: "Watching".to_owned(),
            watched: Some(5),
        };

        assert_eq!(listed.line(12), "On your list · Watching · 5 of 12");
        assert_eq!(listed.line(0), "On your list · Watching");
        assert_eq!(listed.line(5), "On your list · Watching");
    }

    #[test]
    fn chapters_without_a_name_are_counted() {
        let at = Duration::from_secs;
        let segment = |start, end, title: Option<&str>| SeekSegment {
            start: at(start),
            end: at(end),
            title: title.map(str::to_owned),
        };
        let spans = Span::chapters(&[
            segment(0, 90, Some("Opening")),
            segment(90, 600, Some("  ")),
            segment(600, 604, None),
        ]);

        assert_eq!(
            spans
                .iter()
                .map(|span| (span.name.as_str(), span.pictured_at.as_secs()))
                .collect::<Vec<_>>(),
            [("Opening", 4), ("Chapter 2", 94), ("Chapter 3", 602)]
        );
        assert!(Span::chapters(&[segment(0, 600, Some("Film"))]).is_empty());
    }

    #[test]
    fn a_film_without_chapters_has_scenes_at_whole_minutes() {
        let names = |minutes: u64| {
            Span::scenes(Duration::from_secs(minutes * MINUTE))
                .into_iter()
                .map(|scene| scene.name)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            names(24),
            ["3:00", "6:00", "10:00", "13:00", "17:00", "20:00"]
        );
        assert_eq!(names(112).len(), 14);
        assert_eq!(names(112)[0], "7:00");
        assert_eq!(names(600).len(), 14);
        assert!(names(9).is_empty());
    }
}
