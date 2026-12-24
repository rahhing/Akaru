use std::{cell::RefCell, collections::VecDeque};

use akaru_app::{
    AniListEntry, AniListStatus, HomeSection, MangaTitle, ProfileId, ReadingError, TodayRow,
    reading_status,
};
use akaru_focus::{Direction, Flow, Focus, Intent, Row, RowId};
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use super::{home, notice};
use crate::{
    AppWindow, Feature, Feed, FocusState, HomeData, MangaShelf, Notice, NovelsData, ReadingStory,
    focus::{self, PageFocus},
    keys::Pressed,
    styles::{self, DayRows, Shelf, ShelfState, Stops},
    text,
};

pub(super) struct Recent<K, V>(VecDeque<(ProfileId, K, V)>);

impl<K, V> Default for Recent<K, V> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<K: Eq, V> Recent<K, V> {
    pub fn remember(&mut self, profile: &ProfileId, key: K, value: V) {
        self.0
            .retain(|(owner, id, _)| owner == profile && *id != key);
        self.0.push_front((profile.clone(), key, value));
        self.0.truncate(32);
    }

    pub fn entries<'a>(&'a self, profile: &'a ProfileId) -> impl Iterator<Item = (&'a K, &'a V)> {
        self.0
            .iter()
            .filter(move |(owner, _, _)| owner == profile)
            .map(|(_, key, value)| (key, value))
    }
}

pub(super) const LIMIT: usize = 12;
pub(super) const LISTS: u64 = 40000;
pub(super) const GENRES: u64 = 50000;
pub(super) const TOOLS: u64 = 60000;

pub(super) fn failure(subject: &str, error: &ReadingError) -> Notice {
    if error.is_offline() {
        notice::offline()
    } else {
        notice::failure(subject, error)
    }
}

pub(super) fn story(html: &str) -> SharedString {
    text::one_paragraph(&text::strip_markup(html)).into()
}

pub(super) fn follow_story(ui: &AppWindow, measured: impl Fn() + 'static) {
    let story = ui.global::<ReadingStory>();

    story.set_expanded(false);
    story.set_lengthy(false);
    story.on_measured(measured);
}

pub(super) fn story_item(ui: &AppWindow, item: i32) -> Option<i32> {
    ui.global::<ReadingStory>().get_lengthy().then_some(item)
}

pub(super) fn toggle_story(ui: &AppWindow) {
    let story = ui.global::<ReadingStory>();

    story.set_expanded(!story.get_expanded());
}

pub(super) fn heading(status: AniListStatus) -> &'static str {
    match status {
        AniListStatus::Paused => "On hold",
        AniListStatus::Current | AniListStatus::Repeating => "Continue reading",
        _ => reading_status(status),
    }
}

pub(super) fn progress(entry: &AniListEntry) -> (String, f32) {
    let volumes = entry.progress == 0 && entry.progress_volumes > 0;
    let (unit, read) = if volumes {
        ("Volume", entry.progress_volumes)
    } else {
        ("Chapter", entry.progress)
    };
    let total = entry
        .media
        .as_ref()
        .and_then(|m| if volumes { m.volumes } else { m.chapters });
    let status = reading_status(entry.status);

    match total.filter(|&n| n > 0) {
        Some(n) if read > 0 => (
            format!("{unit} {read} of {n}"),
            (read as f32 / n as f32).min(1.0),
        ),
        Some(n) => (crate::text::count(n as usize, "chapter", "chapters"), 0.0),
        None if read > 0 => (format!("{unit} {read} · {status}"), 0.0),
        None => (status.into(), 0.0),
    }
}

pub(super) fn action(number: &str, started: bool) -> String {
    if !started {
        "Read".into()
    } else if number.trim().is_empty() || number.chars().count() > 12 {
        "Continue reading".into()
    } else {
        format!("Continue · Chapter {number}")
    }
}

pub(super) fn cover_note(title: &MangaTitle) -> String {
    let year = (title.year > 0).then(|| title.year.to_string());
    let volumes = title
        .volumes
        .map(|volumes| text::count(volumes as usize, "volume", "volumes"));
    let chapters = title
        .total
        .map(|chapters| text::count(chapters as usize, "chapter", "chapters"));

    let length = if title.novel {
        volumes.or(chapters)
    } else {
        chapters.or(volumes)
    };

    year.into_iter()
        .chain(length)
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn controls(feature: &Feature) -> Option<Row> {
    (!feature.item.title.is_empty()).then(|| {
        Row::new(
            focus::row(0),
            Flow::Horizontal,
            focus::indexed(if feature.action.is_empty() { 1 } else { 2 }),
        )
    })
}

pub(super) fn turn(ui: &AppWindow, pressed: &Pressed, feature: &Feature) -> Option<i32> {
    let focus = ui.global::<FocusState>();

    if feature.count <= 1
        || !focus.get_visible()
        || focus.get_section() != feature.section
        || focus.get_row() != 0
    {
        return None;
    }

    let last = i32::from(!feature.action.is_empty());
    let step = match pressed.routed().intent? {
        Intent::Move(Direction::Left) if focus.get_index() == 0 => -1,
        Intent::Move(Direction::Right) if focus.get_index() == last => 1,
        _ => return None,
    };
    Some((feature.index + step).rem_euclid(feature.count))
}

pub(super) fn sync(
    ui: &AppWindow,
    focus: &RefCell<PageFocus>,
    shelves: ModelRc<MangaShelf>,
    feature: &Feature,
    novel: bool,
) {
    let style = styles::shown(ui);
    let feed = ui.global::<Feed>();
    let home = ui.global::<HomeData>();
    let novels = ui.global::<NovelsData>();
    let phases = novels.get_shelf_states();
    let state = |index| {
        if novel {
            phases.row_data(index).unwrap_or_default()
        } else {
            0
        }
    };
    let tools = Row::new(
        focus::row(home.get_actions_row()),
        Flow::Horizontal,
        focus::indexed(if novel { 4 } else { 1 }),
    );

    let mut shelves: Vec<_> = shelves
        .iter()
        .enumerate()
        .map(|(index, shelf)| Shelf {
            section: (index == 0 && style.words)
                .then_some(HomeSection::Today(TodayRow::ContinueWatching)),
            row: Row::new(
                focus::row(index as i32 + 1),
                Flow::Horizontal,
                focus::indexed(
                    shelf
                        .entries
                        .row_count()
                        .max(usize::from(state(index) == 2)),
                ),
            ),
            state: match state(index) {
                1 => ShelfState::Loading,
                2 => ShelfState::Retry,
                _ => ShelfState::Ready,
            },
        })
        .collect();
    let mut feature = controls(feature);

    let day = (style.shows_day && !shelves.is_empty()).then(|| {
        let stops = shelves.remove(0).row;

        if let Some(row) = feature.take() {
            shelves.insert(
                0,
                Shelf {
                    section: Some(HomeSection::Today(TodayRow::ContinueWatching)),
                    row,
                    state: ShelfState::Ready,
                },
            );
        }
        DayRows {
            stops,
            week: None,
            stacked: feed.get_stacked_day(),
        }
    });
    let stops = Stops {
        feature,
        tools: Some(tools),
        shelves,
        lead: feed.get_lead_count().max(0) as usize,
        lead_first: feed.get_lead_first().max(0) as usize,
        lanes: home::shelf_lanes(ui),
        day,
    };
    let mut rows = (style.order)(stops);

    if novel && novels.get_genres().row_count() > 0 {
        let shelves = novels.get_shelves();
        let before = novels.get_filter_before().max(0) as u64;
        let mut expanded = Vec::new();

        for row in rows {
            let number = row.id.0;
            let controls = |id, count| Row::new(RowId(id), Flow::Horizontal, focus::indexed(count));

            if number > 0 && number == before {
                expanded.push(controls(GENRES, novels.get_genres().row_count()));
            }
            if number > 0
                && shelves
                    .row_data(number as usize - 1)
                    .is_some_and(|s| s.entries.row_count() > 0)
            {
                expanded.push(controls(LISTS + number, 1));
            }
            expanded.push(row);
        }
        rows = expanded;
    }

    let mut focus = focus.borrow_mut();
    if focus.set_rows(rows) {
        focus.sync(ui);
    }
}

pub(super) fn card(ui: &AppWindow, shelves: ModelRc<MangaShelf>, focus: Focus) -> Option<i32> {
    let row = usize::try_from(focus.row.0).ok()?.checked_sub(1)?;
    let shelf = shelves.row_data(row)?;
    let index = focus::item_index(focus);

    if row == 0 && index == shelf.entries.row_count() && styles::shown(ui).words {
        let feed = ui.global::<Feed>();
        let next = feed.get_lead_first() + feed.get_lead_count();

        feed.set_lead_first(if next < index as i32 { next } else { 0 });
        return None;
    }

    let id = shelf.entries.row_data(index)?.id;
    let style = styles::shown(ui);

    if style.follows && (!style.words || row == 0) {
        let feed = ui.global::<Feed>();
        let feature = feed.get_feature();
        if feature.item.id == id && !feature.action.is_empty() {
            feed.invoke_play();
            return None;
        }
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use akaru_app::{AniListId, MangaDetails, MangaTitle, ProfileId, ReadingError};

    use super::{Recent, action, cover_note, failure};
    use crate::{NoticeAct, NoticeKind};

    #[test]
    fn offline_mode_leads_to_downloads_and_not_to_another_try() {
        let offline = failure("The chapters", &ReadingError::Offline);
        let broken = failure("The chapters", &ReadingError::NoPages);

        assert_eq!(
            (offline.kind, offline.act),
            (NoticeKind::Offline, NoticeAct::Downloads)
        );
        assert_eq!(
            (broken.kind, broken.act),
            (NoticeKind::Failed, NoticeAct::Retry)
        );
    }

    #[test]
    fn recent_lists_are_bounded_and_do_not_cross_profiles() {
        let one = ProfileId::new("one");
        let two = ProfileId::new("two");
        let mut cache = Recent::default();

        for index in 0..40 {
            cache.remember(&one, index, 1);
        }
        cache.remember(&one, 39, 2);

        assert_eq!(cache.entries(&one).count(), 32);
        assert_eq!(cache.entries(&one).next(), Some((&39, &2)));
        assert_eq!(cache.entries(&two).count(), 0);

        cache.remember(&two, 39, 3);

        assert_eq!(cache.entries(&one).count(), 0);
        assert_eq!(cache.entries(&two).next(), Some((&39, &3)));
    }

    #[test]
    fn a_cover_tells_the_year_and_the_length_that_fits_its_kind() {
        let title = |year, total, volumes, novel| MangaTitle {
            id: AniListId::new(1),
            title: String::new(),
            aliases: Vec::new(),
            description: String::new(),
            cover: String::new(),
            banner: String::new(),
            year,
            total,
            volumes,
            novel,
            details: MangaDetails::default(),
        };

        assert_eq!(
            cover_note(&title(2023, Some(1), None, false)),
            "2023 · 1 chapter"
        );
        assert_eq!(
            cover_note(&title(2012, Some(400), Some(40), true)),
            "2012 · 40 volumes"
        );
        assert_eq!(cover_note(&title(2023, None, None, false)), "2023");
        assert_eq!(cover_note(&title(0, None, None, false)), "");
    }

    #[test]
    fn a_new_work_does_not_claim_a_saved_place() {
        assert_eq!(action("1", false), "Read");
        assert_eq!(action("4.5", true), "Continue · Chapter 4.5");
        assert_eq!(action("", true), "Continue reading");
    }
}
