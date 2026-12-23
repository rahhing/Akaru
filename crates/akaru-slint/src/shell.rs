use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use akaru_app::SavedCardKey;
use akaru_focus::{
    Flow, Intent, Item, ItemKey, Navigator, Outcome, Rect, Row, RowId, Section, SectionId, Target,
};
use jiff::{Timestamp as JiffTimestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, DiscoverControls, DiscoverScheduleDay, DiscoverScheduleEntry, Episode, FocusState,
    HoverCard, Ids, Notice, Poster, SeerrData, Slide,
    artwork::{Artwork, Job, Kind},
    catalog::{Aired, Catalog, Shelf, ShelfKind, Title, now_seconds},
    concealed::Concealed,
    focus::Chrome,
    keys::Pressed,
    loader::{self, Source, Update},
    pages::notice,
    text,
};

const SLIDE_LIMIT: usize = 12;
const MANGA_SLIDE_LIMIT: usize = 6;
const EXTRA_ROW: u64 = 10;
const SCHEDULE_ROW: u64 = 120;
const SCHEDULE_DAY_ROWS: u64 = 256;
const ART_RETRY: Duration = Duration::from_secs(60);
const MAX_SEQUEL_SOURCES: usize = 24;
const SEQUEL_CACHE_AGE: Duration = Duration::from_secs(4 * 60 * 60);
const GENRE_LIMIT: usize = 14;

fn tab_notice(ui: &AppWindow) -> Notice {
    let plex = ui.global::<crate::PlexDiscoverData>();
    let seerr = ui.global::<SeerrData>();
    let tab = ui.get_tab();

    if tab >= 0 && tab == plex.get_tab_index() {
        plex.get_notice()
    } else if tab >= 0 && tab == seerr.get_discover_tab() {
        seerr.get_rails_notice()
    } else {
        ui.global::<DiscoverControls>().get_notice()
    }
}

#[derive(Clone, Copy)]
struct Graph {
    rail: SectionId,
    content: SectionId,
    tabs_row: RowId,
    chips_row: RowId,
    trending_row: RowId,
    aired_row: RowId,
    seerr_rail_row: RowId,
}

struct DiscoverShelf {
    kind: ShelfKind,
    focus: RowId,
    model: Rc<VecModel<Poster>>,
}

struct ScheduleDay {
    first_row: RowId,
    model: Rc<VecModel<DiscoverScheduleEntry>>,
}

pub struct Shell {
    ui: slint::Weak<AppWindow>,
    graph: Graph,
    active: Cell<bool>,
    loading_discover: Cell<bool>,
    navigator: RefCell<Navigator>,
    catalog: RefCell<Catalog>,
    title_kinds: RefCell<Option<HashMap<i32, akaru_app::AniListKind>>>,
    concealed: RefCell<Rc<Concealed>>,
    images: RefCell<HashMap<(i32, Kind), Image>>,
    banners: RefCell<HashSet<i32>>,
    offsets: RefCell<HashMap<RowId, f32>>,
    focus_geometry_dirty: Cell<bool>,
    #[cfg(test)]
    pub(crate) focus_graph_builds: Cell<usize>,
    slides: Rc<VecModel<Slide>>,
    genres: Rc<VecModel<SharedString>>,
    manga_genres: Rc<VecModel<SharedString>>,
    trending: Rc<VecModel<Poster>>,
    aired: Rc<VecModel<Episode>>,
    shelves: RefCell<Vec<DiscoverShelf>>,
    manga_slides: Rc<VecModel<Slide>>,
    schedule: RefCell<Vec<ScheduleDay>>,
    schedule_columns: Cell<usize>,
    jobs_failed: RefCell<HashMap<JobKey, Instant>>,
    discover_runtime: RefCell<Option<tokio::runtime::Handle>>,
    jobs_started: RefCell<HashSet<JobKey>>,
    discover_app: RefCell<Option<Weak<akaru_app::App>>>,
    sequel_owner: RefCell<Option<SequelOwner>>,
    sequel_next: Cell<Option<Instant>>,
    sequel_loading: Cell<bool>,
}

type JobKey = (i32, Kind, String);
type SequelOwner = (akaru_app::ProfileId, i32);

impl Graph {
    fn read(ui: &AppWindow) -> Self {
        let ids = ui.global::<Ids>();
        let section = |id: i32| SectionId(id.unsigned_abs());
        let row = |id: i32| RowId(u64::from(id.unsigned_abs()));

        Self {
            rail: section(ids.get_rail()),
            content: section(ids.get_content()),
            tabs_row: row(ids.get_tabs_row()),
            chips_row: row(ids.get_chips_row()),
            trending_row: row(ids.get_trending_row()),
            aired_row: row(ids.get_aired_row()),
            seerr_rail_row: row(ids.get_seerr_rail_row()),
        }
    }

    fn seerr_row(&self, rail: usize) -> RowId {
        RowId(self.seerr_rail_row.0 + rail as u64)
    }

    fn seerr_rail(&self, row: RowId) -> Option<i32> {
        row.0
            .checked_sub(self.seerr_rail_row.0)
            .and_then(|rail| i32::try_from(rail).ok())
    }
}

impl Shell {
    pub fn new(ui: &AppWindow) -> Rc<Self> {
        let shell = Rc::new(Self {
            ui: ui.as_weak(),
            graph: Graph::read(ui),
            active: Cell::new(false),
            loading_discover: Cell::new(false),
            navigator: RefCell::new(Navigator::new()),
            catalog: RefCell::new(Catalog::default()),
            title_kinds: RefCell::default(),
            concealed: RefCell::default(),
            images: RefCell::new(HashMap::new()),
            banners: RefCell::new(HashSet::new()),
            offsets: RefCell::new(HashMap::new()),
            focus_geometry_dirty: Cell::new(false),
            #[cfg(test)]
            focus_graph_builds: Cell::new(0),
            slides: Rc::new(VecModel::default()),
            genres: Rc::new(VecModel::default()),
            manga_genres: Rc::new(VecModel::default()),
            trending: Rc::new(VecModel::default()),
            aired: Rc::new(VecModel::default()),
            shelves: RefCell::default(),
            manga_slides: Rc::new(VecModel::default()),
            schedule: RefCell::default(),
            schedule_columns: Cell::new(1),
            jobs_failed: RefCell::default(),
            discover_runtime: RefCell::default(),
            jobs_started: RefCell::default(),
            discover_app: RefCell::default(),
            sequel_owner: RefCell::default(),
            sequel_next: Cell::new(None),
            sequel_loading: Cell::new(false),
        });

        ui.set_slides(ModelRc::from(shell.slides.clone()));
        ui.set_genres(ModelRc::from(shell.genres.clone()));
        ui.set_trending(ModelRc::from(shell.trending.clone()));
        ui.set_aired(ModelRc::from(shell.aired.clone()));
        ui.global::<DiscoverControls>()
            .set_notice(notice::loading());
        ui.global::<DiscoverControls>()
            .set_manga_slides(ModelRc::from(shell.manga_slides.clone()));

        let discover = ui.global::<DiscoverControls>();

        discover.set_manga_genres(ModelRc::from(shell.manga_genres.clone()));

        let weak = Rc::downgrade(&shell);

        discover.on_manga_genre_selected(move |index| {
            if let Some(shell) = weak.upgrade() {
                shell.select_manga_genre(index);
            }
        });

        let weak = Rc::downgrade(&shell);

        ui.global::<DiscoverControls>()
            .on_need_shelf_art(move |row| {
                if let Some(shell) = weak.upgrade() {
                    shell.load_shelf_art(row);
                    if row == (EXTRA_ROW + ShelfKind::PastSeason as u64) as i32 {
                        shell.load_recommendations();
                    }
                }
            });

        let weak = Rc::downgrade(&shell);

        ui.global::<DiscoverControls>()
            .on_schedule_size(move |columns| {
                if let Some(shell) = weak.upgrade() {
                    let columns = columns.clamp(1, 4) as usize;
                    if shell.schedule_columns.replace(columns) != columns {
                        shell.refresh_content();
                    }
                }
            });

        let weak = Rc::downgrade(&shell);

        ui.global::<DiscoverControls>()
            .on_need_schedule_art(move |day| {
                if let Some(shell) = weak.upgrade()
                    && let Ok(day) = usize::try_from(day)
                {
                    shell.load_schedule_art(day);
                }
            });

        shell.build_static_sections(ui);
        shell.refresh_content();

        let handle = shell.clone();

        ui.on_genre_selected(move |index| handle.select_genre(index));

        let handle = shell.clone();

        ui.on_scrolled(move |row, offset| handle.scrolled(row, offset));

        shell
    }

    pub fn set_discover_app(&self, app: &Arc<akaru_app::App>) {
        *self.discover_app.borrow_mut() = Some(Arc::downgrade(app));
    }

    fn discover_profile(&self) -> Option<(SequelOwner, Arc<akaru_app::TrackingProfile>)> {
        let app = self.discover_app.borrow().as_ref()?.upgrade()?;
        let tracking = app.tracking().ok()?;
        let akaru_app::AniListAuthState::SignedIn { account, .. } =
            tracking.anilist_state().ok()?
        else {
            return None;
        };
        Some(((tracking.profile_id().clone(), account.user_id), tracking))
    }

    fn reconcile_sequel_owner(&self) {
        let current = self.discover_profile().map(|(owner, _)| owner);
        let mut previous = self.sequel_owner.borrow_mut();

        if *previous == current {
            return;
        }
        *previous = current;
        self.sequel_next.set(None);
        self.title_kinds.borrow_mut().take();

        let mut catalog = self.catalog.borrow_mut();

        catalog
            .shelves
            .retain(|shelf| shelf.kind != ShelfKind::MissedSequels);
        self.shelves
            .borrow_mut()
            .retain(|shelf| shelf.kind != ShelfKind::MissedSequels);
    }

    fn load_recommendations(self: &Rc<Self>) {
        let Some(runtime) = self.discover_runtime.borrow().clone() else {
            return;
        };

        self.reconcile_sequel_owner();
        if self.sequel_loading.get()
            || self
                .sequel_next
                .get()
                .is_some_and(|next| Instant::now() < next)
        {
            return;
        }

        let Some((owner, profile)) = self.discover_profile() else {
            return;
        };
        let Ok(view) = profile.anilist_list(
            akaru_app::AniListScope::Account,
            akaru_app::AniListKind::Anime,
        ) else {
            return;
        };
        let snapshot = view.snapshot();
        let already_listed = snapshot
            .iter()
            .filter_map(|entry| i32::try_from(entry.key.id.get()).ok())
            .collect::<HashSet<_>>();
        let mut finished = snapshot
            .iter()
            .filter(|entry| {
                matches!(
                    entry.status,
                    akaru_app::AniListStatus::Completed
                        | akaru_app::AniListStatus::Repeating
                        | akaru_app::AniListStatus::Paused
                )
            })
            .collect::<Vec<_>>();

        finished.sort_by_key(|entry| std::cmp::Reverse(entry.updated_at));

        let sources = finished
            .into_iter()
            .filter_map(|entry| i32::try_from(entry.key.id.get()).ok())
            .take(MAX_SEQUEL_SOURCES)
            .collect::<Vec<_>>();

        if sources.is_empty() {
            self.sequel_next
                .set(Some(Instant::now() + Duration::from_secs(60)));
            return;
        }
        self.sequel_loading.set(true);

        let task = runtime.spawn(crate::catalog::missed_sequels(sources, already_listed));
        let weak = Rc::downgrade(self);

        let _ = slint::spawn_local(async move {
            let result = task.await;
            let Some(shell) = weak.upgrade() else { return };

            shell.sequel_loading.set(false);
            if shell
                .discover_profile()
                .is_none_or(|(current, _)| current != owner)
            {
                shell.reconcile_sequel_owner();
                return;
            }
            if let Ok(Ok(titles)) = result {
                shell
                    .sequel_next
                    .set(Some(Instant::now() + SEQUEL_CACHE_AGE));
                shell.install_sequels(titles);
            } else {
                shell
                    .sequel_next
                    .set(Some(Instant::now() + Duration::from_secs(15 * 60)));
            }
        });
    }

    fn install_sequels(&self, titles: Vec<Title>) {
        self.title_kinds.borrow_mut().take();

        let mut catalog = self.catalog.borrow_mut();
        let mut shelves = self.shelves.borrow_mut();

        catalog
            .shelves
            .retain(|shelf| shelf.kind != ShelfKind::MissedSequels);
        shelves.retain(|shelf| shelf.kind != ShelfKind::MissedSequels);
        if !titles.is_empty() {
            let index = catalog
                .shelves
                .iter()
                .position(|shelf| shelf.kind == ShelfKind::Upcoming)
                .unwrap_or(catalog.shelves.len());

            catalog.shelves.insert(
                index,
                Shelf {
                    kind: ShelfKind::MissedSequels,
                    titles,
                },
            );
            shelves.insert(
                index,
                DiscoverShelf {
                    kind: ShelfKind::MissedSequels,
                    focus: RowId(EXTRA_ROW + ShelfKind::MissedSequels as u64),
                    model: Rc::new(VecModel::default()),
                },
            );
        }
        drop(shelves);
        drop(catalog);
        if let Some(ui) = self.ui.upgrade() {
            self.select_genre(ui.get_genre());
        }
    }

    pub fn set_active(&self, active: bool) {
        self.active.set(active);
    }

    pub fn load_discover(
        self: &Rc<Self>,
        runtime: &tokio::runtime::Handle,
        source: Source,
        refresh: bool,
    ) {
        *self.discover_runtime.borrow_mut() = (source == Source::AniList).then(|| runtime.clone());
        if self.loading_discover.replace(true) {
            return;
        }

        if self.discover_empty() {
            self.set_notice(notice::loading());
        }

        let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
        let task = runtime.spawn(async move {
            loader::run(source, refresh, |update| {
                let _ = send.send(update);
            })
            .await;
        });
        let weak = Rc::downgrade(self);

        let _ = slint::spawn_local(async move {
            while let Some(update) = receive.recv().await {
                let Some(shell) = weak.upgrade() else {
                    task.abort();
                    return;
                };
                match update {
                    Update::Catalog(catalog) => shell.install_catalog(catalog),
                    Update::Artwork(artwork) => shell.install_artwork(artwork),
                    Update::Failed(error) => shell.discover_failed(&error),
                    Update::Outdated => shell.discover_outdated(),
                }
            }

            if let Some(shell) = weak.upgrade() {
                shell.loading_discover.set(false);
                if let Some(ui) = shell.ui.upgrade() {
                    ui.global::<crate::HomeData>().invoke_schedule_updated();
                }
            }
        });
    }

    pub fn restore_slide(&self, ui: &AppWindow, slide: i32) {
        let slides = if ui.get_tab() == 2 {
            &self.manga_slides
        } else {
            &self.slides
        };

        ui.set_slide_index(slide.clamp(0, slides.row_count().saturating_sub(1) as i32));
    }

    pub fn browse_focus(&self) -> Option<akaru_focus::Focus> {
        self.navigator.borrow().focus()
    }

    pub fn restore_browse_focus(&self, ui: &AppWindow, focus: akaru_focus::Focus) {
        self.focus_on(ui, Target::item(focus.section, focus.row, focus.item));
    }

    pub fn focus_on(&self, ui: &AppWindow, target: Target) {
        self.navigator.borrow_mut().focus_on(target);
        self.sync_focus(ui);
    }

    pub fn refresh_discover(&self) {
        self.refresh_content();
    }

    pub fn resume(&self) {
        self.reconcile_sequel_owner();
        if let Some(ui) = self.ui.upgrade() {
            self.build_static_sections(&ui);
            self.publish_shelves(
                self.genres
                    .row_data(ui.get_genre().max(0) as usize)
                    .as_ref()
                    .filter(|_| ui.get_genre() > 0),
                now_seconds(),
            );
            self.refresh_content();
            self.sync_focus(&ui);
        }
    }

    pub fn set_notice(&self, notice: Notice) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<DiscoverControls>().set_notice(notice);
            self.refresh_content();
        }
    }

    pub fn discover_failed(&self, error: &loader::LoadError) {
        let mut notice = notice::failure("Discover", error);

        if !self.discover_empty() {
            notice.title = "New titles couldn’t be loaded. These were saved earlier.".into();
        }
        self.set_notice(notice);
    }

    pub fn discover_outdated(&self) {
        let mut notice = notice::failed("Discover");

        notice.title = "New titles couldn’t be loaded. These were saved earlier.".into();
        self.set_notice(notice);
    }

    fn discover_empty(&self) -> bool {
        let catalog = self.catalog.borrow();

        catalog.trending.is_empty()
            && catalog.aired.is_empty()
            && catalog.scheduled.is_empty()
            && catalog.shelves.iter().all(|shelf| shelf.titles.is_empty())
    }

    pub(crate) fn public_airings(&self, now: i64) -> (bool, bool, Vec<Aired>) {
        let catalog = self.catalog.borrow();
        (
            self.loading_discover.get(),
            catalog.schedule_available,
            catalog.upcoming(now),
        )
    }

    pub(crate) fn public_releases_since(&self, start: i64) -> Vec<Aired> {
        self.catalog.borrow().releases_since(start)
    }

    pub fn install_catalog(self: &Rc<Self>, mut catalog: Catalog) {
        self.reconcile_sequel_owner();
        if let Some(sequels) = self
            .catalog
            .borrow()
            .shelves
            .iter()
            .find(|shelf| shelf.kind == ShelfKind::MissedSequels)
            .cloned()
        {
            let index = catalog
                .shelves
                .iter()
                .position(|shelf| shelf.kind == ShelfKind::Upcoming)
                .unwrap_or(catalog.shelves.len());

            catalog.shelves.insert(index, sequels);
        }

        let live_ids = catalog
            .trending
            .iter()
            .chain(catalog.aired.iter().map(|item| &item.title))
            .chain(catalog.scheduled.iter().map(|item| &item.title))
            .chain(catalog.shelves.iter().flat_map(|shelf| &shelf.titles))
            .map(|title| title.id)
            .collect::<HashSet<_>>();

        self.images
            .borrow_mut()
            .retain(|(id, _), _| live_ids.contains(id));
        self.jobs_failed
            .borrow_mut()
            .retain(|(id, _, _), _| live_ids.contains(id));

        let now = now_seconds();

        *self.banners.borrow_mut() = catalog
            .trending
            .iter()
            .chain(catalog.aired.iter().map(|aired| &aired.title))
            .chain(catalog.shelves.iter().flat_map(|shelf| &shelf.titles))
            .filter(|title| title.banner.is_some())
            .map(|title| title.id)
            .collect();

        let genres: Vec<SharedString> = std::iter::once("All".into())
            .chain(top_genres(&catalog.trending).into_iter().map(Into::into))
            .collect();
        let manga_genres = catalog
            .shelves
            .iter()
            .find(|shelf| shelf.kind == ShelfKind::Manga)
            .map_or_else(Vec::new, |shelf| manga_genres(&shelf.titles));
        let manga_genre = self
            .ui
            .upgrade()
            .and_then(|ui| usize::try_from(ui.global::<DiscoverControls>().get_manga_genre()).ok())
            .and_then(|index| self.manga_genres.row_data(index))
            .and_then(|selected| manga_genres.iter().position(|label| *label == selected))
            .unwrap_or_default() as i32;
        let aired: Vec<Episode> = catalog
            .aired
            .iter()
            .map(|aired| self.episode(aired, now))
            .collect();

        let selected_genre = self
            .ui
            .upgrade()
            .and_then(|ui| usize::try_from(ui.get_genre()).ok())
            .and_then(|index| self.genres.row_data(index));
        let genre = selected_genre
            .and_then(|selected| genres.iter().position(|label| *label == selected))
            .unwrap_or_default() as i32;

        self.genres.set_vec(genres);
        self.manga_genres.set_vec(manga_genres);
        self.aired.set_vec(aired);

        let shelves = catalog
            .shelves
            .iter()
            .map(|shelf| DiscoverShelf {
                kind: shelf.kind,
                focus: RowId(EXTRA_ROW + shelf.kind as u64),
                model: Rc::new(VecModel::default()),
            })
            .collect::<Vec<_>>();
        let current = shelves
            .iter()
            .map(|shelf| shelf.focus)
            .collect::<HashSet<_>>();

        self.offsets
            .borrow_mut()
            .retain(|row, _| !current.contains(row));
        *self.shelves.borrow_mut() = shelves;
        *self.catalog.borrow_mut() = catalog;
        self.title_kinds.borrow_mut().take();
        self.show_slides();

        if let Some(ui) = self.ui.upgrade() {
            ui.set_genre(genre);
            ui.global::<DiscoverControls>().set_manga_genre(manga_genre);
            ui.global::<crate::HomeData>().invoke_schedule_updated();

            ui.global::<DiscoverControls>()
                .set_notice(if self.discover_empty() {
                    notice::empty(
                        "Nothing to show right now",
                        "AniList didn’t send any titles. Try again in a moment.",
                        "Try again",
                        crate::NoticeAct::Retry,
                    )
                } else {
                    Notice::default()
                });
        }

        self.install_schedule();
        self.select_genre(genre);
        self.warm_discover_tab();
    }

    pub fn title_kind(&self, id: i32) -> Option<akaru_app::AniListKind> {
        self.title_kinds
            .borrow_mut()
            .get_or_insert_with(|| index_kinds(&self.catalog.borrow()))
            .get(&id)
            .copied()
    }

    pub fn title_for_id(&self, id: i32) -> Option<(Title, akaru_app::AniListKind)> {
        use akaru_app::AniListKind;

        let catalog = self.catalog.borrow();
        catalog
            .trending
            .iter()
            .chain(catalog.aired.iter().map(|item| &item.title))
            .chain(catalog.scheduled.iter().map(|item| &item.title))
            .find(|title| title.id == id)
            .map(|title| (title.clone(), AniListKind::Anime))
            .or_else(|| {
                catalog.shelves.iter().find_map(|shelf| {
                    shelf
                        .titles
                        .iter()
                        .find(|title| title.id == id)
                        .map(|title| {
                            let kind = if shelf.kind.manga() {
                                AniListKind::Manga
                            } else {
                                AniListKind::Anime
                            };
                            (title.clone(), kind)
                        })
                })
            })
    }

    pub fn warm_discover_tab(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        match ui.get_tab() {
            1 => {
                self.load_schedule_art(0);
                self.load_schedule_art(1);
            }
            2 => {
                self.load_shelf_art(-1);
                self.load_shelf_art((EXTRA_ROW + ShelfKind::Manga as u64) as i32);
            }
            _ => {}
        }
    }

    fn install_schedule(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let timezone = TimeZone::system();
        let now = JiffTimestamp::now();

        let today = now.to_zoned_datetime(timezone.clone()).date();
        let catalog = self.catalog.borrow();
        let days = grouped_airings(&catalog.scheduled, now, &timezone);
        let mut models = Vec::new();
        let mut rows = Vec::new();

        for (index, (date, entries)) in days.into_iter().enumerate() {
            let first_row = RowId(SCHEDULE_ROW + index as u64 * SCHEDULE_DAY_ROWS);
            let cards = entries
                .into_iter()
                .map(|(slot, entry, zoned)| {
                    let id = entry.title.id;
                    let image = self.image(id, Kind::Cover);

                    let image = if image.size().width > 0 {
                        image
                    } else {
                        self.image(id, Kind::Banner)
                    };
                    let time = format!("{:02}:{:02}", zoned.hour(), zoned.minute());
                    let when = if zoned.timestamp() <= now {
                        "aired at"
                    } else {
                        "airs at"
                    };
                    DiscoverScheduleEntry {
                        key: slot as i32,
                        id,
                        title: entry.title.title.as_str().into(),
                        time: format!("Episode {} {when} {time}", entry.episode).into(),
                        thumbnail: image,
                        synopsis: text::strip_markup(&entry.title.synopsis).into(),
                    }
                })
                .collect::<Vec<_>>();
            let model = Rc::new(VecModel::from(cards));

            rows.push(DiscoverScheduleDay {
                heading: date.strftime("%A, %b %-d").to_string().into(),
                today: date == today,
                first_row: first_row.0 as i32,
                entries: ModelRc::from(model.clone()),
            });
            models.push(ScheduleDay { first_row, model });
        }
        drop(catalog);
        *self.schedule.borrow_mut() = models;
        ui.global::<DiscoverControls>()
            .set_schedule_days(ModelRc::from(rows.as_slice()));
    }

    fn load_schedule_art(self: &Rc<Self>, day: usize) {
        let schedule = self.schedule.borrow();
        let Some(day) = schedule.get(day) else { return };
        let catalog = self.catalog.borrow();

        let jobs = day
            .model
            .iter()
            .filter_map(|card| {
                let entry = catalog.scheduled.get(usize::try_from(card.key).ok()?)?;
                let (kind, url) = if let Some(cover) = &entry.title.cover {
                    (Kind::Cover, cover.clone())
                } else {
                    (Kind::Banner, entry.title.banner.clone()?)
                };
                Some(Job {
                    id: entry.title.id,
                    kind,
                    url,
                })
            })
            .collect::<Vec<_>>();

        drop(schedule);
        drop(catalog);
        self.queue_art(jobs);
    }

    fn load_shelf_art(self: &Rc<Self>, row: i32) {
        let row = u64::try_from(row).ok().map(RowId);
        let catalog = self.catalog.borrow();
        let mut jobs = Vec::new();

        if let Some(row) = row {
            let Some(shelf) = catalog
                .shelves
                .iter()
                .find(|shelf| RowId(EXTRA_ROW + shelf.kind as u64) == row)
            else {
                return;
            };
            for title in &shelf.titles {
                if let Some(url) = title.cover.clone() {
                    jobs.push(Job {
                        id: title.id,
                        kind: Kind::Cover,
                        url,
                    });
                }
            }
        } else {
            for slide in self.manga_slides.iter() {
                if let Some(title) = catalog
                    .shelves
                    .iter()
                    .flat_map(|shelf| &shelf.titles)
                    .find(|title| title.id == slide.id)
                {
                    for (kind, url) in [(Kind::Cover, &title.cover), (Kind::Banner, &title.banner)]
                    {
                        if let Some(url) = url {
                            jobs.push(Job {
                                id: title.id,
                                kind,
                                url: url.clone(),
                            });
                        }
                    }
                }
            }
        }
        drop(catalog);
        self.queue_art(jobs);
    }

    fn queue_art(self: &Rc<Self>, mut jobs: Vec<Job>) {
        let Some(runtime) = self.discover_runtime.borrow().clone() else {
            return;
        };
        let mut started = self.jobs_started.borrow_mut();
        let images = self.images.borrow();
        let failed = self.jobs_failed.borrow();
        let now = Instant::now();

        jobs.retain(|job| {
            let key = (job.id, job.kind, job.url.clone());
            !images.contains_key(&(job.id, job.kind))
                && failed.get(&key).is_none_or(|retry| now >= *retry)
                && started.insert(key)
        });
        drop(failed);
        drop(images);
        drop(started);
        if jobs.is_empty() {
            return;
        }

        let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
        let task = runtime.spawn(async move {
            loader::shelf_art(jobs, |job, artwork| {
                let _ = send.send((job, artwork));
            })
            .await;
        });
        let weak = Rc::downgrade(self);

        let _ = slint::spawn_local(async move {
            while let Some((job, art)) = receive.recv().await {
                let Some(shell) = weak.upgrade() else {
                    task.abort();
                    return;
                };
                let key = (job.id, job.kind, job.url);

                shell.jobs_started.borrow_mut().remove(&key);
                if let Some(art) = art {
                    shell.jobs_failed.borrow_mut().remove(&key);
                    shell.install_artwork(art);
                } else {
                    shell
                        .jobs_failed
                        .borrow_mut()
                        .insert(key, Instant::now() + ART_RETRY);
                }
            }
        });
    }

    pub fn install_artwork(&self, artwork: Artwork) {
        let image = Image::from_rgba8(artwork.pixels);
        let id = artwork.id;
        let kind = artwork.kind;
        let has_banner = self.banners.borrow().contains(&id);

        self.images.borrow_mut().insert((id, kind), image.clone());

        for row in 0..self.trending.row_count() {
            let Some(mut poster) = self.trending.row_data(row).filter(|poster| poster.id == id)
            else {
                continue;
            };

            match kind {
                Kind::Cover => poster.cover = image.clone(),
                Kind::Banner => poster.banner = image.clone(),
                Kind::Still | Kind::Square | Kind::Card(_) => {}
            }

            self.trending.set_row_data(row, poster);
        }

        for shelf in self.shelves.borrow().iter() {
            for row in 0..shelf.model.row_count() {
                let Some(mut poster) = shelf.model.row_data(row).filter(|poster| poster.id == id)
                else {
                    continue;
                };

                match kind {
                    Kind::Cover => poster.cover = image.clone(),
                    Kind::Banner => poster.banner = image.clone(),
                    Kind::Still | Kind::Square | Kind::Card(_) => continue,
                }
                shelf.model.set_row_data(row, poster);
            }
        }
        for slides in [&self.slides, &self.manga_slides] {
            for row in 0..slides.row_count() {
                let Some(mut slide) = slides.row_data(row).filter(|slide| slide.id == id) else {
                    continue;
                };

                match kind {
                    Kind::Cover => slide.cover = image.clone(),
                    Kind::Banner => slide.banner = image.clone(),
                    Kind::Still | Kind::Square | Kind::Card(_) => continue,
                }
                slides.set_row_data(row, slide);
            }
        }

        if kind == Kind::Cover || kind == Kind::Banner {
            for day in self.schedule.borrow().iter() {
                for row in 0..day.model.row_count() {
                    let Some(mut card) = day.model.row_data(row).filter(|card| card.id == id)
                    else {
                        continue;
                    };
                    if kind == Kind::Cover || card.thumbnail.size().width == 0 {
                        card.thumbnail = image.clone();
                        day.model.set_row_data(row, card);
                    }
                }
            }
        }

        if kind == Kind::Banner || !has_banner {
            for row in 0..self.aired.row_count() {
                let Some(mut episode) = self.aired.row_data(row).filter(|episode| episode.id == id)
                else {
                    continue;
                };

                episode.thumbnail = image.clone();
                self.aired.set_row_data(row, episode);
            }
        }

        if let Some(ui) = self.ui.upgrade() {
            let hover = ui.global::<HoverCard>();
            let mut poster = hover.get_poster();

            if self.active.get() && hover.get_open() && poster.id == id {
                match kind {
                    Kind::Cover => poster.cover = image,
                    Kind::Banner => poster.banner = image,
                    Kind::Still | Kind::Square | Kind::Card(_) => {}
                }

                hover.set_poster(poster);
            }
        }
    }

    pub fn handle_key(&self, text: &str, repeat: bool) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let routed = Pressed {
            repeat,
            ..Pressed::plain(text)
        }
        .routed();
        let state = ui.global::<FocusState>();
        let has_focus = self.navigator.borrow().focus().is_some();

        if routed.reveals_focus && !state.get_visible() && has_focus {
            state.set_visible(true);
            ui.global::<HoverCard>().set_open(false);
            self.sync_focus(&ui);

            if matches!(routed.intent, Some(Intent::Move(_))) {
                return true;
            }
        }

        match routed.intent {
            Some(Intent::Move(direction)) => {
                if self.focus_geometry_dirty.get() {
                    self.refresh_content();
                }

                let outcome = self.navigator.borrow_mut().navigate(direction);

                self.settle(&ui, outcome)
            }
            Some(Intent::Activate) => self.activate(&ui),
            Some(Intent::Back | Intent::Dismiss) => {
                let hover = ui.global::<HoverCard>();

                if hover.get_open() {
                    hover.set_open(false);
                    return true;
                }

                let outcome = self.navigator.borrow_mut().back();

                self.settle(&ui, outcome)
            }
            Some(Intent::Menu) | None => false,
        }
    }

    fn settle(&self, ui: &AppWindow, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Moved(_) => {
                self.sync_focus(ui);
                true
            }
            Outcome::Held => true,
            Outcome::Unhandled => false,
        }
    }

    fn activate(&self, ui: &AppWindow) -> bool {
        let Some(focus) = self.navigator.borrow().focus() else {
            return false;
        };
        let graph = self.graph;
        let key = i32::try_from(focus.item.0).unwrap_or_default();

        if focus.section == graph.content && focus.row == RowId(notice::ROW as u64) {
            ui.global::<crate::Notices>().invoke_act(tab_notice(ui).act);
            return true;
        }

        if focus.section == graph.content
            && focus.row.0 >= 80
            && ui.get_tab() == ui.global::<crate::PlexDiscoverData>().get_tab_index()
        {
            ui.global::<crate::PlexDiscoverData>().invoke_select(key);
            return true;
        }

        if focus.section == graph.content && focus.row.0 >= SCHEDULE_ROW && ui.get_tab() == 1 {
            let id = usize::try_from(key).ok().and_then(|slot| {
                self.catalog
                    .borrow()
                    .scheduled
                    .get(slot)
                    .map(|entry| entry.title.id)
            });

            if let Some(id) = id {
                ui.invoke_open_title(id);
            }
            return true;
        }

        if focus.section == graph.content
            && let Some(rail) = graph.seerr_rail(focus.row)
        {
            ui.global::<SeerrData>().invoke_open_card(rail, key);
            return true;
        }

        match (focus.section, focus.row) {
            (section, row) if section == graph.content && row == graph.tabs_row => {
                if key == 3 {
                    ui.global::<crate::DiscoverControls>()
                        .set_provider_open(true);
                } else {
                    ui.invoke_tab_selected(key);
                }
            }
            (section, row) if section == graph.content && row == graph.chips_row => {
                if ui.get_tab() == 2 {
                    self.select_manga_genre(key);
                } else {
                    ui.set_genre(key);
                    self.select_genre(key);
                }
            }
            (section, _) if section == graph.content => ui.invoke_open_title(key),
            (section, _) if section == graph.rail => ui.invoke_navigate(key),
            _ => return false,
        }

        true
    }

    fn select_genre(&self, index: i32) {
        let genre = usize::try_from(index)
            .ok()
            .filter(|&index| index > 0)
            .and_then(|index| self.genres.row_data(index));
        let now = now_seconds();
        let posters: Vec<Poster> = self
            .catalog
            .borrow()
            .trending
            .iter()
            .filter(|title| {
                genre.as_ref().is_none_or(|genre| {
                    title
                        .genres
                        .iter()
                        .any(|candidate| candidate == genre.as_str())
                })
            })
            .map(|title| self.poster(title, now))
            .collect();

        self.trending.set_vec(posters);
        self.offsets.borrow_mut().remove(&self.graph.trending_row);
        self.publish_shelves(genre.as_ref(), now);
        self.refresh_content();
    }

    fn selected_manga_genre(&self, index: i32) -> Option<SharedString> {
        (index > 0)
            .then(|| self.manga_genres.row_data(index as usize))
            .flatten()
    }

    fn select_manga_genre(&self, index: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let discover = ui.global::<DiscoverControls>();

        if index < 0 || index as usize >= self.manga_genres.row_count() {
            return;
        }

        let genre = self.selected_manga_genre(index);
        let prepared = {
            let catalog = self.catalog.borrow();
            let shelves = self.shelves.borrow();
            catalog
                .shelves
                .iter()
                .zip(shelves.iter())
                .find(|(_, state)| state.kind == ShelfKind::Manga)
                .map(|(shelf, state)| {
                    (
                        state.focus,
                        state.model.clone(),
                        self.shelf_cards(shelf, genre.as_ref(), now_seconds()),
                    )
                })
        };

        discover.set_manga_genre(index);
        if let Some((row, model, cards)) = prepared {
            model.set_vec(cards);
            self.offsets.borrow_mut().remove(&row);
        }
        self.refresh_content();
    }

    fn shelf_cards(&self, shelf: &Shelf, genre: Option<&SharedString>, now: i64) -> Vec<Poster> {
        shelf
            .titles
            .iter()
            .filter(|title| {
                genre.is_none_or(|selected| {
                    title.genres.iter().any(|label| label == selected.as_str())
                })
            })
            .map(|title| {
                let mut poster = self.poster(title, now);

                if shelf.kind.manga() {
                    poster.action = "Read".into();
                    poster.releasing = false;
                    poster.next_episode = SharedString::new();
                }
                poster
            })
            .collect()
    }

    fn publish_shelves(&self, genre: Option<&SharedString>, now: i64) {
        let Some(ui) = self.ui.upgrade() else { return };
        let catalog = self.catalog.borrow();
        let shelves = self.shelves.borrow();
        let mut anime = Vec::new();
        let mut manga = Vec::new();
        let manga_genre =
            self.selected_manga_genre(ui.global::<DiscoverControls>().get_manga_genre());

        for (shelf, state) in catalog.shelves.iter().zip(shelves.iter()) {
            let selected = if state.kind == ShelfKind::Manga {
                manga_genre.as_ref()
            } else if state.kind.filters_by_genre() {
                genre
            } else {
                None
            };
            let cards = self.shelf_cards(shelf, selected, now);

            state.model.set_vec(cards);

            let rail = crate::DiscoverShelfRow {
                heading: state.kind.label().into(),
                cards: ModelRc::from(state.model.clone()),
                row_id: state.focus.0 as i32,
                has_manga_genres: state.kind == ShelfKind::Manga,
            };
            if state.kind.manga() {
                manga.push(rail);
            } else {
                anime.push(rail);
            }
        }
        drop(shelves);
        drop(catalog);

        let discover = ui.global::<DiscoverControls>();

        discover.set_anime_shelves(ModelRc::from(anime.as_slice()));
        discover.set_manga_shelves(ModelRc::from(manga.as_slice()));
    }

    fn scrolled(&self, row: i32, offset: f32) {
        if !offset.is_finite() {
            return;
        }

        let row = RowId(u64::from(row.unsigned_abs()));
        let previous = self.offsets.borrow_mut().insert(row, offset);
        if previous.unwrap_or_default() != offset {
            self.focus_geometry_dirty.set(true);
        }
    }

    fn build_static_sections(&self, ui: &AppWindow) {
        self.navigator
            .borrow_mut()
            .set_section(Chrome::read(ui).bar(ui, self.graph.content));
    }

    pub fn refresh_navigation(&self, ui: &AppWindow) {
        self.build_static_sections(ui);
        self.refresh_content();
        self.sync_focus(ui);
    }

    fn refresh_content(&self) {
        self.focus_geometry_dirty.set(false);
        #[cfg(test)]
        self.focus_graph_builds
            .set(self.focus_graph_builds.get() + 1);

        let graph = self.graph;
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let offsets = self.offsets.borrow();
        let offset = |row: RowId| offsets.get(&row).copied().unwrap_or_default();
        let poster_width = 190.0
            * ui.global::<crate::ShellLayout>().get_media_card_scale()
            * ui.global::<crate::Look>().get_card_size();
        let poster_pitch = poster_width + 20.;
        let poster_body = poster_width * 1.45;
        let seerr = ui.global::<SeerrData>();
        let plex = ui.global::<crate::PlexDiscoverData>();

        let provider_tab = (plex.get_tab_index() >= 0 && ui.get_tab() == plex.get_tab_index())
            || (seerr.get_discover_tab() >= 0 && ui.get_tab() == seerr.get_discover_tab());
        let visible_tabs = if provider_tab {
            &[3][..]
        } else {
            &[0, 1, 2, 3][..]
        };
        let tabs = visible_tabs
            .iter()
            .copied()
            .map(|index| Item::new(ItemKey(index)));

        if plex.get_tab_index() >= 0 && ui.get_tab() == plex.get_tab_index() {
            drop(offsets);

            let models = plex.get_rails();
            let rails = models.iter().enumerate().map(|(index, rail)| {
                let items = rail.entries.iter().enumerate().map(|(col, item)| {
                    Item::at(
                        item_key(item.id),
                        Rect::new(col as f32 * poster_pitch, 0.0, poster_width, poster_body),
                    )
                });
                Row::new(RowId(80 + index as u64), Flow::Horizontal, items)
            });
            let section = Section::new(graph.content)
                .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
                .with_rows(rails);

            self.install_content(
                &ui,
                section,
                if models.row_count() == 0 {
                    graph.tabs_row
                } else {
                    RowId(80)
                },
            );
            return;
        }

        if seerr.get_discover_tab() >= 0 && ui.get_tab() == seerr.get_discover_tab() {
            drop(offsets);

            let rail_models = seerr.get_rails();
            let rails = rail_models.iter().enumerate().map(|(index, rail)| {
                let cards = (0..rail.cards.row_count()).map(|card| {
                    Item::at(
                        ItemKey(card as u64),
                        Rect::new(card as f32 * poster_pitch, 0.0, poster_width, poster_body),
                    )
                });

                Row::new(graph.seerr_row(index), Flow::Horizontal, cards)
            });
            let section = Section::new(graph.content)
                .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
                .with_rows(rails);

            let preferred = if rail_models.row_count() == 0 {
                graph.tabs_row
            } else {
                graph.seerr_row(0)
            };

            self.install_content(&ui, section, preferred);
            return;
        }

        if ui.get_tab() == 1 {
            let columns = self.schedule_columns.get();
            let dates = self.schedule.borrow();
            let mut rows = Vec::new();

            for day in dates.iter() {
                let cards = day.model.iter().collect::<Vec<_>>();
                for (line, cards) in cards.chunks(columns).enumerate() {
                    rows.push(Row::new(
                        RowId(day.first_row.0 + line as u64),
                        Flow::Horizontal,
                        cards.iter().map(|card| Item::new(item_key(card.key))),
                    ));
                }
            }

            let preferred = dates.first().map_or(graph.tabs_row, |day| day.first_row);
            let section = Section::new(graph.content)
                .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
                .with_rows(rows);

            drop(dates);
            drop(offsets);
            self.install_content(&ui, section, preferred);
            return;
        }

        let manga_tab = ui.get_tab() == 2;
        let shelves = self.shelves.borrow();

        let shelf_rows = shelves
            .iter()
            .filter(|shelf| shelf.kind.manga() == manga_tab)
            .filter(|shelf| shelf.model.row_count() > 0)
            .map(|shelf| {
                let row_offset = offset(shelf.focus);
                Row::new(
                    shelf.focus,
                    Flow::Horizontal,
                    shelf.model.iter().enumerate().map(|(index, poster)| {
                        Item::at(
                            item_key(poster.id),
                            Rect::new(
                                index as f32 * poster_pitch + row_offset,
                                0.0,
                                poster_width,
                                poster_body,
                            ),
                        )
                    }),
                )
            })
            .collect::<Vec<_>>();

        if manga_tab {
            let preferred = shelves
                .iter()
                .find(|shelf| shelf.kind.manga() && shelf.model.row_count() > 0)
                .map_or(graph.tabs_row, |shelf| shelf.focus);
            let chips =
                (0..self.manga_genres.row_count()).map(|index| Item::new(ItemKey(index as u64)));
            let section = Section::new(graph.content)
                .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
                .with_row(Row::new(graph.chips_row, Flow::Horizontal, chips))
                .with_rows(shelf_rows);

            drop(shelves);
            drop(offsets);
            self.install_content(&ui, section, preferred);
            return;
        }

        let chips = (0..self.genres.row_count()).map(|index| Item::new(ItemKey(index as u64)));

        let trending_offset = offset(graph.trending_row);
        let trending = self.trending.iter().enumerate().map(|(index, poster)| {
            let x = index as f32 * poster_pitch + trending_offset;

            Item::at(
                item_key(poster.id),
                Rect::new(x, 0.0, poster_width, poster_body),
            )
        });
        let episode_width = ui.get_browse_episode_size();
        let episode_pitch = ui.get_browse_episode_pitch();
        let aired_offset = offset(graph.aired_row);

        let aired = self.aired.iter().enumerate().map(|(index, episode)| {
            let x = index as f32 * episode_pitch + aired_offset;

            Item::at(
                item_key(episode.key),
                Rect::new(x, 0.0, episode_width, episode_width * 9.0 / 16.0),
            )
        });
        let section = Section::new(graph.content)
            .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
            .with_row(Row::new(graph.chips_row, Flow::Horizontal, chips))
            .with_row(Row::new(graph.trending_row, Flow::Horizontal, trending))
            .with_row(Row::new(graph.aired_row, Flow::Horizontal, aired))
            .with_rows(shelf_rows);

        drop(offsets);

        self.install_content(&ui, section, graph.trending_row);
    }

    fn install_content(&self, ui: &AppWindow, section: Section, preferred_row: RowId) {
        let graph = self.graph;
        let section = section.with_rows(notice::row(&tab_notice(ui)));

        let section = Chrome::read(ui).content(section).on_back(graph.rail);

        let mut navigator = self.navigator.borrow_mut();

        let reshaped = navigator.set_section(section);
        let preferred = navigator.prefer(Target::row(graph.content, preferred_row));

        drop(navigator);

        if reshaped || preferred {
            self.sync_focus(ui);
        }
    }

    fn sync_focus(&self, ui: &AppWindow) {
        if !self.active.get() {
            return;
        }

        let navigator = self.navigator.borrow();
        let state = ui.global::<FocusState>();

        match navigator.focus() {
            Some(focus) => {
                state.set_section(i32::try_from(focus.section.0).unwrap_or(-1));
                state.set_row(i32::try_from(focus.row.0).unwrap_or(-1));
                state.set_item(i32::try_from(focus.item.0).unwrap_or(-1));
                state.set_index(
                    navigator
                        .focus_index()
                        .and_then(|index| i32::try_from(index).ok())
                        .unwrap_or(-1),
                );
            }
            None => {
                state.set_section(-1);
                state.set_row(-1);
                state.set_item(-1);
                state.set_index(-1);
            }
        }
    }

    pub(crate) fn cached_banner(&self, id: akaru_app::AniListId) -> Option<Image> {
        let id = i32::try_from(id.get()).ok()?;

        self.images.borrow().get(&(id, Kind::Banner)).cloned()
    }

    fn image(&self, id: i32, kind: Kind) -> Image {
        self.images
            .borrow()
            .get(&(id, kind))
            .cloned()
            .unwrap_or_default()
    }

    fn poster(&self, title: &Title, now: i64) -> Poster {
        Poster {
            id: title.id,
            title: title.title.as_str().into(),
            alt_title: title.alt_title.as_str().into(),
            season: text::season_line(title.season.as_deref(), title.year).into(),
            format_line: text::format_line(
                title.season.as_deref(),
                title.year,
                title.format.as_deref(),
            )
            .into(),
            cover: self.image(title.id, Kind::Cover),
            banner: self.image(title.id, Kind::Banner),
            has_banner: title.banner.is_some(),
            score: title.score.map_or(0, i32::from),
            score_text: title.score.map(text::score_text).unwrap_or_default().into(),
            releasing: title.releasing,
            next_episode: title
                .next_episode
                .map(|next| {
                    format!(
                        "Episode {} in {}",
                        next.episode,
                        text::until(next.airing_at - now)
                    )
                })
                .unwrap_or_default()
                .into(),
            action: "Watch".into(),
            cover_url: title.cover.clone().unwrap_or_default().into(),
            banner_url: title.banner.clone().unwrap_or_default().into(),
            progress: 0.0,
            progress_text: SharedString::new(),
            library: false,
            status_label: SharedString::new(),
        }
    }

    pub fn conceal_with(&self, concealed: Rc<Concealed>) {
        self.concealed.replace(concealed);
        self.show_slides();
    }

    pub fn show_slides(&self) {
        let catalog = self.catalog.borrow();
        let concealed = self.concealed.borrow();
        let now = now_seconds();

        let pictured = |title: &&Title| title.banner.is_some() || title.cover.is_none();
        let id = |title: &Title| akaru_app::AniListId::new(title.id.unsigned_abs());
        let open_anime = |title: &&Title| {
            !concealed.holds(&SavedCardKey::Title(akaru_app::TitleKey::AniList(id(
                title,
            ))))
        };
        let open_manga = |title: &&Title| !concealed.holds(&SavedCardKey::Manga(id(title)));

        let slides = catalog
            .trending
            .iter()
            .filter(pictured)
            .filter(open_anime)
            .take(SLIDE_LIMIT)
            .map(|title| self.slide(title, now))
            .collect::<Vec<_>>();
        let manga = catalog
            .shelves
            .iter()
            .find(|shelf| shelf.kind == ShelfKind::Manga)
            .map_or(&[][..], |shelf| &shelf.titles);
        let mut manga_titles = manga
            .iter()
            .filter(pictured)
            .filter(open_manga)
            .take(MANGA_SLIDE_LIMIT)
            .collect::<Vec<_>>();

        if manga_titles.is_empty() {
            manga_titles.extend(manga.iter().filter(open_manga).take(MANGA_SLIDE_LIMIT));
        }

        let manga_slides = manga_titles
            .into_iter()
            .map(|title| Slide {
                episodes: "Manga".into(),
                releasing: false,
                ..self.slide(title, now)
            })
            .collect::<Vec<_>>();

        self.slides.set_vec(slides);
        self.manga_slides.set_vec(manga_slides);

        if let Some(ui) = self.ui.upgrade() {
            let shown = if ui.get_tab() == 2 {
                &self.manga_slides
            } else {
                &self.slides
            };
            let last = shown.row_count().saturating_sub(1) as i32;

            ui.set_slide_index(ui.get_slide_index().clamp(0, last));
        }
    }

    fn slide(&self, title: &Title, now: i64) -> Slide {
        let genres: Vec<SharedString> = title
            .genres
            .iter()
            .take(3)
            .map(|genre| genre.as_str().into())
            .collect();
        let airing_now = title.next_episode.is_some_and(|next| next.airing_at > now);

        Slide {
            id: title.id,
            title: title.title.as_str().into(),
            genres: ModelRc::from(Rc::new(VecModel::from(genres))),
            score: title.score.map_or(0, i32::from),
            score_text: title.score.map(text::score_text).unwrap_or_default().into(),
            releasing: airing_now,
            episodes: text::released_line(
                title.next_episode.map(|next| next.episode),
                title.episodes,
                title.format.as_deref() == Some("MOVIE"),
            )
            .into(),
            synopsis: text::strip_markup(&title.synopsis).into(),
            cover: self.image(title.id, Kind::Cover),
            banner: self.image(title.id, Kind::Banner),
            has_banner: title.banner.is_some(),
        }
    }

    fn episode(&self, aired: &Aired, now: i64) -> Episode {
        let title = &aired.title;
        let thumbnail = if title.banner.is_some() {
            self.image(title.id, Kind::Banner)
        } else {
            self.image(title.id, Kind::Cover)
        };

        Episode {
            key: episode_key(title.id, aired.episode),
            unseen: false,
            anonymous_series: false,
            id: title.id,
            series: title.title.as_str().into(),
            season: 0,
            episode: i32::try_from(aired.episode).unwrap_or_default(),
            total: title
                .episodes
                .map(|total| total.to_string())
                .unwrap_or_default()
                .into(),
            length: title
                .duration
                .map(|minutes| text::length(minutes.into()))
                .unwrap_or_default()
                .into(),
            badge: text::ago(now - aired.aired_at).into(),
            thumbnail,
            progress: 0.0,
            left: SharedString::new(),
            title: SharedString::new(),
            thumbnail_url: SharedString::new(),
            backdrop_url: SharedString::new(),
        }
    }
}

fn grouped_airings<'a>(
    airing: &'a [Aired],
    now: JiffTimestamp,
    timezone: &TimeZone,
) -> BTreeMap<Date, Vec<(usize, &'a Aired, ZonedDateTime)>> {
    let today = now.to_zoned_datetime(timezone.clone()).date();
    let mut groups = BTreeMap::<_, Vec<_>>::new();

    for (index, entry) in airing.iter().enumerate() {
        let Ok(at) = JiffTimestamp::from_second(entry.aired_at) else {
            continue;
        };
        let zoned = at.to_zoned_datetime(timezone.clone());
        if zoned.date() >= today {
            groups
                .entry(zoned.date())
                .or_default()
                .push((index, entry, zoned));
        }
    }
    for day in groups.values_mut() {
        day.sort_by_key(|(_, entry, _)| entry.aired_at);
    }
    groups
}

fn index_kinds(catalog: &Catalog) -> HashMap<i32, akaru_app::AniListKind> {
    use akaru_app::AniListKind;

    let mut kinds = HashMap::new();

    for title in catalog.trending.iter().chain(
        catalog
            .aired
            .iter()
            .chain(&catalog.scheduled)
            .map(|item| &item.title),
    ) {
        kinds.insert(title.id, AniListKind::Anime);
    }
    for shelf in &catalog.shelves {
        let kind = if shelf.kind.manga() {
            AniListKind::Manga
        } else {
            AniListKind::Anime
        };
        for title in &shelf.titles {
            kinds.entry(title.id).or_insert(kind);
        }
    }
    kinds
}

#[cfg(test)]
#[test]
fn card_kinds_keep_discover_priority_across_overlapping_shelves() {
    use akaru_app::AniListKind;

    let title = |id| Title {
        id,
        ..Default::default()
    };
    let catalog = Catalog {
        trending: vec![title(2)],
        shelves: vec![
            Shelf {
                kind: ShelfKind::Manga,
                titles: vec![title(1), title(2)],
            },
            Shelf {
                kind: ShelfKind::Upcoming,
                titles: vec![title(1), title(3)],
            },
        ],
        ..Default::default()
    };
    let kinds = index_kinds(&catalog);

    assert_eq!(kinds.len(), 3);
    assert_eq!(kinds[&1], AniListKind::Manga);
    assert_eq!(kinds[&2], AniListKind::Anime);
    assert_eq!(kinds[&3], AniListKind::Anime);
}

fn manga_genres(titles: &[Title]) -> Vec<SharedString> {
    let labels = titles
        .iter()
        .flat_map(|title| &title.genres)
        .filter(|label| !label.is_empty() && label.as_str() != "All")
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    std::iter::once("All")
        .chain(labels)
        .map(Into::into)
        .collect()
}

fn top_genres(titles: &[Title]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();

    for genre in titles.iter().flat_map(|title| &title.genres) {
        *counts.entry(genre.as_str()).or_default() += 1;
    }

    let mut genres: Vec<(&str, usize)> = counts.into_iter().collect();

    genres.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    genres
        .into_iter()
        .take(GENRE_LIMIT)
        .map(|(genre, _)| genre.to_owned())
        .collect()
}

fn item_key(key: i32) -> ItemKey {
    ItemKey(u64::from(key.unsigned_abs()))
}

fn episode_key(id: i32, episode: u32) -> i32 {
    id.saturating_mul(1000)
        .saturating_add(i32::try_from(episode % 1000).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genres_are_ranked_by_frequency_then_name() {
        let titles = [
            Title {
                genres: vec!["Drama".to_owned(), "Action".to_owned()],
                ..Title::default()
            },
            Title {
                genres: vec!["Action".to_owned(), "Comedy".to_owned()],
                ..Title::default()
            },
        ];

        assert_eq!(top_genres(&titles), ["Action", "Comedy", "Drama"]);
    }

    #[test]
    fn episode_keys_stay_unique_per_title_and_episode() {
        assert_ne!(episode_key(171_018, 3), episode_key(171_018, 4));
        assert_ne!(episode_key(171_018, 3), episode_key(171_019, 3));
    }
}

#[cfg(test)]
mod inline_schedule_tests {
    use super::*;

    #[test]
    fn discover_airings_group_in_local_time_and_sort_across_dst() {
        let format = |date: &str| date.parse::<JiffTimestamp>().unwrap();
        let event = |date: &str| Aired {
            title: Title::default(),
            episode: 3,
            aired_at: format(date).as_second(),
        };
        let rows = [
            event("2026-03-08T10:30:00Z"),
            event("2026-03-08T07:30:00Z"),
            event("2026-03-08T08:15:00Z"),
            event("2026-03-09T08:15:00Z"),
        ];

        let groups = grouped_airings(
            &rows,
            format("2026-03-08T19:00:00Z"),
            &TimeZone::get("America/Los_Angeles").unwrap(),
        );
        let days = groups.into_iter().collect::<Vec<_>>();

        assert_eq!(days.len(), 2);

        let (first, events) = &days[0];

        assert_eq!(first.to_string(), "2026-03-08");
        assert_eq!(
            events
                .iter()
                .map(|(index, _, when)| (*index, when.hour(), when.minute()))
                .collect::<Vec<_>>(),
            vec![(2, 0, 15), (0, 3, 30)]
        );
    }
}
