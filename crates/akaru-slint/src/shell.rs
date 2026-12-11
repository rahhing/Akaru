use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
};

use akaru_focus::{
    Boundary, Direction, Flow, Intent, Item, ItemKey, Navigator, Outcome, Rect, Row, RowId,
    Section, SectionId, Target,
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, Episode, FocusState, HoverCard, Ids, Poster, SeerrData, Slide,
    artwork::{Artwork, Kind},
    catalog::{Aired, Catalog, Title, now_seconds},
    keys::Pressed,
    loader::{self, Source, Update},
    text,
};

const SLIDE_LIMIT: usize = 12;
const GENRE_LIMIT: usize = 14;
const RAIL_WIDTH: f32 = 80.0;
const PAGE_PADDING: f32 = 32.0;
const POSTER_WIDTH: f32 = 250.0;
const POSTER_PITCH: f32 = 266.0;
const POSTER_BODY: f32 = POSTER_WIDTH * 4.0 / 3.0;
const EPISODE_GAP: f32 = 16.0;
const SEERR_CARD_WIDTH: f32 = 160.0;
const SEERR_CARD_HEIGHT: f32 = 240.0;
const SEERR_CARD_PITCH: f32 = 176.0;

#[derive(Clone, Copy)]
struct Graph {
    rail: SectionId,
    content: SectionId,
    top: SectionId,
    rail_row: RowId,
    menu_row: RowId,
    tabs_row: RowId,
    chips_row: RowId,
    trending_row: RowId,
    aired_row: RowId,
    seerr_rail_row: RowId,
}

pub struct Shell {
    ui: slint::Weak<AppWindow>,
    graph: Graph,
    active: Cell<bool>,
    loading_discover: Cell<bool>,
    navigator: RefCell<Navigator>,
    catalog: RefCell<Catalog>,
    images: RefCell<HashMap<(i32, Kind), Image>>,
    banners: RefCell<HashSet<i32>>,
    offsets: RefCell<HashMap<RowId, f32>>,
    slides: Rc<VecModel<Slide>>,
    genres: Rc<VecModel<SharedString>>,
    trending: Rc<VecModel<Poster>>,
    aired: Rc<VecModel<Episode>>,
}

impl Graph {
    fn read(ui: &AppWindow) -> Self {
        let ids = ui.global::<Ids>();
        let section = |id: i32| SectionId(id.unsigned_abs());
        let row = |id: i32| RowId(u64::from(id.unsigned_abs()));

        Self {
            rail: section(ids.get_rail()),
            content: section(ids.get_content()),
            top: section(ids.get_top()),
            rail_row: row(ids.get_rail_row()),
            menu_row: row(ids.get_menu_row()),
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
            images: RefCell::new(HashMap::new()),
            banners: RefCell::new(HashSet::new()),
            offsets: RefCell::new(HashMap::new()),
            slides: Rc::new(VecModel::default()),
            genres: Rc::new(VecModel::default()),
            trending: Rc::new(VecModel::default()),
            aired: Rc::new(VecModel::default()),
        });

        ui.set_slides(ModelRc::from(shell.slides.clone()));
        ui.set_genres(ModelRc::from(shell.genres.clone()));
        ui.set_trending(ModelRc::from(shell.trending.clone()));
        ui.set_aired(ModelRc::from(shell.aired.clone()));
        ui.set_status("Loading".into());

        shell.build_static_sections(ui);
        shell.refresh_content();

        let handle = shell.clone();

        ui.on_genre_selected(move |index| handle.select_genre(index));

        let handle = shell.clone();

        ui.on_scrolled(move |row, offset| handle.scrolled(row, offset));

        shell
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
        if self.loading_discover.replace(true) {
            return;
        }

        if refresh {
            self.set_status("Refreshing Discover…");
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
                    Update::Status(status) => shell.set_status(&status),
                }
            }

            if let Some(shell) = weak.upgrade() {
                shell.loading_discover.set(false);
            }
        });
    }

    pub fn refresh_discover(&self) {
        self.refresh_content();
    }

    pub fn resume(&self) {
        if let Some(ui) = self.ui.upgrade() {
            self.build_static_sections(&ui);
            self.sync_focus(&ui);
        }
    }

    pub fn set_status(&self, status: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_status(status.into());
        }
    }

    pub fn install_catalog(&self, catalog: Catalog) {
        let now = now_seconds();

        *self.banners.borrow_mut() = catalog
            .trending
            .iter()
            .chain(catalog.aired.iter().map(|aired| &aired.title))
            .filter(|title| title.banner.is_some())
            .map(|title| title.id)
            .collect();

        let slides: Vec<Slide> = catalog
            .trending
            .iter()
            .filter(|title| title.banner.is_some() || title.cover.is_none())
            .take(SLIDE_LIMIT)
            .map(|title| self.slide(title, now))
            .collect();
        let genres: Vec<SharedString> = std::iter::once("All".into())
            .chain(top_genres(&catalog.trending).into_iter().map(Into::into))
            .collect();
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
        let last_slide = slides.len().saturating_sub(1) as i32;

        self.slides.set_vec(slides);
        self.genres.set_vec(genres);
        self.aired.set_vec(aired);
        *self.catalog.borrow_mut() = catalog;

        if let Some(ui) = self.ui.upgrade() {
            ui.set_genre(genre);
            ui.set_slide_index(ui.get_slide_index().clamp(0, last_slide));
            ui.set_status(SharedString::new());
        }

        self.select_genre(genre);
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
                Kind::Square => {}
            }

            self.trending.set_row_data(row, poster);
        }

        for row in 0..self.slides.row_count() {
            let Some(mut slide) = self.slides.row_data(row).filter(|slide| slide.id == id) else {
                continue;
            };

            match kind {
                Kind::Cover => slide.cover = image.clone(),
                Kind::Banner => slide.banner = image.clone(),
                Kind::Square => {}
            }

            self.slides.set_row_data(row, slide);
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

            if poster.id == id {
                match kind {
                    Kind::Cover => poster.cover = image,
                    Kind::Banner => poster.banner = image,
                    Kind::Square => {}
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

        if focus.section == graph.content
            && focus.row.0 >= 80
            && ui.get_tab() == ui.global::<crate::PlexDiscoverData>().get_tab_index()
        {
            ui.global::<crate::PlexDiscoverData>().invoke_select(key);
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
                ui.set_genre(key);
                self.select_genre(key);
            }
            (section, _) if section == graph.content => ui.invoke_open_title(key),
            (section, _) if section == graph.rail => ui.invoke_navigate(key),
            (section, _) if section == graph.top => ui.invoke_menu_navigate(key),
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
        self.refresh_content();
    }

    fn scrolled(&self, row: i32, offset: f32) {
        self.offsets
            .borrow_mut()
            .insert(RowId(u64::from(row.unsigned_abs())), offset);
        self.refresh_content();
    }

    fn build_static_sections(&self, ui: &AppWindow) {
        let graph = self.graph;
        let rail_keys: Vec<Item> = ui
            .get_rail_top()
            .iter()
            .chain(ui.get_rail_bottom().iter())
            .filter(|item| !item.hidden)
            .map(|item| Item::new(item_key(item.key)))
            .collect();
        let menu = ui.get_menu();
        let menu_keys = menu
            .iter()
            .enumerate()
            .filter(|(_, label)| !label.is_empty())
            .map(|(index, _)| Item::new(ItemKey(index as u64)));
        let mut navigator = self.navigator.borrow_mut();

        navigator.set_section(
            Section::new(graph.rail)
                .with_row(Row::new(graph.rail_row, Flow::Vertical, rail_keys))
                .on_boundary(Direction::Right, Boundary::Section(graph.content))
                .on_boundary(Direction::Up, Boundary::Hold)
                .on_boundary(Direction::Down, Boundary::Hold),
        );
        navigator.set_section(
            Section::new(graph.top)
                .with_row(Row::new(graph.menu_row, Flow::Horizontal, menu_keys))
                .on_boundary(Direction::Down, Boundary::Section(graph.content))
                .on_boundary(Direction::Left, Boundary::Section(graph.rail))
                .on_boundary(Direction::Up, Boundary::Hold)
                .on_boundary(Direction::Right, Boundary::Hold)
                .on_back(graph.rail),
        );
    }

    fn refresh_content(&self) {
        let graph = self.graph;
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let offsets = self.offsets.borrow();
        let offset = |row: RowId| offsets.get(&row).copied().unwrap_or_default();
        let seerr = ui.global::<SeerrData>();
        let plex = ui.global::<crate::PlexDiscoverData>();
        let visible_tabs = if plex.get_tab_index() >= 0 && ui.get_tab() == plex.get_tab_index() {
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
                        Rect::new(col as f32 * 150.0, 0.0, 138.0, 249.0),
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
                        Rect::new(
                            card as f32 * SEERR_CARD_PITCH,
                            0.0,
                            SEERR_CARD_WIDTH,
                            SEERR_CARD_HEIGHT,
                        ),
                    )
                });

                Row::new(graph.seerr_row(index), Flow::Horizontal, cards)
            });
            let section = Section::new(graph.content)
                .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
                .with_rows(rails);

            self.install_content(&ui, section, graph.seerr_row(0));
            return;
        }

        let chips = (0..self.genres.row_count()).map(|index| Item::new(ItemKey(index as u64)));

        let trending_offset = offset(graph.trending_row);
        let trending = self.trending.iter().enumerate().map(|(index, poster)| {
            let x = index as f32 * POSTER_PITCH + trending_offset;

            Item::at(
                item_key(poster.id),
                Rect::new(x, 0.0, POSTER_WIDTH, POSTER_BODY),
            )
        });
        let (episode_width, episode_pitch) = episode_metrics(&ui);
        let aired_offset = offset(graph.aired_row);

        let aired = self.aired.iter().enumerate().map(|(index, episode)| {
            let x = index as f32 * episode_pitch + aired_offset;

            Item::at(
                item_key(episode.key),
                Rect::new(x, 0.0, episode_width, episode_width / 2.0),
            )
        });
        let section = Section::new(graph.content)
            .with_row(Row::new(graph.tabs_row, Flow::Horizontal, tabs))
            .with_row(Row::new(graph.chips_row, Flow::Horizontal, chips))
            .with_row(Row::new(graph.trending_row, Flow::Horizontal, trending))
            .with_row(Row::new(graph.aired_row, Flow::Horizontal, aired));

        drop(offsets);

        self.install_content(&ui, section, graph.trending_row);
    }

    fn install_content(&self, ui: &AppWindow, section: Section, preferred_row: RowId) {
        let graph = self.graph;
        let section = section
            .on_boundary(Direction::Up, Boundary::Section(graph.top))
            .on_boundary(Direction::Left, Boundary::Section(graph.rail))
            .on_boundary(Direction::Right, Boundary::Hold)
            .on_boundary(Direction::Down, Boundary::Hold)
            .on_back(graph.rail);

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
                .map(|minutes| format!("{minutes}m"))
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

fn episode_metrics(ui: &AppWindow) -> (f32, f32) {
    let window = ui.window();
    let width = window.size().width as f32 / window.scale_factor();
    let per_view = if width >= 2000.0 {
        4.0
    } else if width >= 1536.0 {
        3.0
    } else {
        2.0
    };
    let column = (width - RAIL_WIDTH - 2.0 * PAGE_PADDING).max(0.0);

    let card = (column - (per_view - 1.0) * EPISODE_GAP) / per_view;

    (card, card + EPISODE_GAP)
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
