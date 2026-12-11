use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    time::Duration,
};

use akaru_app::{
    HomeView, LocalLibraryError, QueueItem, RailKind, TitleKey, TodayLayout, TodayRow,
};
use akaru_focus::{Flow, Focus, Row, RowId, Target};
use slint::{ComponentHandle, Image, ModelRc, SharedString, Timer, TimerMode, VecModel};

use super::{Context, Controller, Saved};
use crate::{
    AppWindow, Episode, HomeData, HomeRail, Ids, MenuRow, PageBackdrop, Poster,
    artwork::Kind,
    cards::{Fetch, install_episode_art, install_poster_art},
    diff_model::{DiffModel, bind},
    focus::{self, Exit, PageFocus},
    navigation::Page,
    picker::{self, PickerError},
};

struct Rail {
    row: RowId,
    kind: RailKind,
    title: String,
    model: Rc<DiffModel<Poster>>,
    wide: Rc<DiffModel<Episode>>,
}

impl Rail {
    fn is_wide(&self) -> bool {
        self.kind == RailKind::OnDeck
    }

    fn len(&self) -> usize {
        if self.is_wide() {
            self.wide.len()
        } else {
            self.model.len()
        }
    }

    fn id_at(&self, index: usize) -> Option<i32> {
        if self.is_wide() {
            self.wide.rows().get(index).map(|episode| episode.id)
        } else {
            self.model.rows().get(index).map(|poster| poster.id)
        }
    }
}

const ADD_SERVER: i32 = 0;
const ADD_FOLDER: i32 = 1;
const CONNECT_ANILIST: i32 = 2;

#[derive(Debug, thiserror::Error)]
enum FolderError {
    #[error("the folder picker is unavailable: {0}")]
    Picker(#[from] PickerError),
    #[error("that folder could not be added: {0}")]
    Library(#[from] LocalLibraryError),
}

const BACKDROP_ROTATION: Duration = Duration::from_secs(9);
const BACKDROP_HOVER_SETTLE: Duration = Duration::from_millis(140);
const BACKDROP_LEAVE_SETTLE: Duration = Duration::from_millis(700);

#[derive(Default)]
struct Backdrop {
    shown: RefCell<String>,
    hovered: RefCell<Option<String>>,
    rotation: Cell<usize>,
    rotate: Timer,
    settle: Timer,
}

pub struct HomeController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    continue_row: RowId,
    aired_row: RowId,
    resume: Rc<DiffModel<Episode>>,
    layout: RefCell<TodayLayout>,
    panel_busy: Cell<bool>,
    panel_keys: RefCell<Vec<QueueItem>>,
    playlist: RefCell<Option<TitleKey>>,
    rails: Vec<Rail>,
    aired: Rc<DiffModel<Episode>>,
    backdrop: Backdrop,
    pending_scroll: Cell<Option<f32>>,
    bindings: RefCell<Vec<Box<dyn Any>>>,
    no_sources: bool,
}

impl HomeController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, view: HomeView) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let series: HashMap<TitleKey, String> = view
            .trending
            .view()
            .snapshot()
            .iter()
            .map(|card| (card.key.clone(), card.title.clone()))
            .collect();
        let banner_url = view
            .hero
            .view()
            .snapshot()
            .front()
            .map(|card| ctx.cards.banner(card))
            .unwrap_or_default();
        let first_rail = ids.get_home_rail_row();
        let no_sources = ctx.app.servers().is_ok_and(|servers| servers.is_empty())
            && ctx.app.library_roots().is_ok_and(|roots| roots.is_empty());

        let rails = view
            .rails
            .iter()
            .filter(|rail| rail.kind != RailKind::ContinueWatching)
            .enumerate()
            .map(|(index, rail)| {
                let row = first_rail + i32::try_from(index).unwrap_or_default();

                (
                    focus::row(row),
                    rail.kind,
                    rail.title.clone(),
                    rail.cards.clone(),
                )
            })
            .collect::<Vec<_>>();

        let controller = Rc::new_cyclic(|me: &Weak<Self>| Self {
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ids.get_home()),
                Exit::ToRail,
            )),
            continue_row: focus::row(ids.get_home_continue_row()),
            aired_row: focus::row(ids.get_home_aired_row()),
            resume: observed(me),
            layout: RefCell::new(ctx.app.today_layout().unwrap_or_default()),
            panel_busy: Cell::new(false),
            panel_keys: RefCell::new(Vec::new()),
            playlist: RefCell::new(None),
            rails: rails
                .iter()
                .map(|(row, kind, title, _)| Rail {
                    row: *row,
                    kind: *kind,
                    title: title.clone(),
                    model: observed(me),
                    wide: observed(me),
                })
                .collect(),
            aired: observed(me),
            backdrop: Backdrop {
                shown: RefCell::new(banner_url.clone()),
                ..Backdrop::default()
            },
            pending_scroll: Cell::new(None),
            bindings: RefCell::new(Vec::new()),
            no_sources,
        });

        let data = ui.global::<HomeData>();

        show_banner(&data, ctx.cards.artwork.image(&banner_url, Kind::Banner));
        data.set_continue_watching(ModelRc::from(controller.resume.clone()));
        data.set_no_sources(no_sources);
        data.set_panel(0);
        controller.display_layout(&data);
        data.set_aired(ModelRc::from(controller.aired.clone()));
        data.set_status(SharedString::new());
        data.set_scroll(0.0);

        let mut bindings: Vec<Box<dyn Any>> = Vec::new();
        let cards = ctx.cards.clone();

        if let Ok(binding) = bind(
            &controller.resume,
            view.continue_watching.view(),
            move |card| cards.wide(&card),
        ) {
            bindings.push(Box::new(binding));
        }

        for ((_, _, _, collection), rail) in rails.iter().zip(&controller.rails) {
            let cards = ctx.cards.clone();

            let binding = if rail.is_wide() {
                bind(&rail.wide, collection.view(), move |card| cards.wide(&card))
                    .map(|binding| Box::new(binding) as Box<dyn Any>)
            } else {
                bind(&rail.model, collection.view(), move |card| {
                    cards.poster(&card, Fetch::Now)
                })
                .map(|binding| Box::new(binding) as Box<dyn Any>)
            };

            if let Ok(binding) = binding {
                bindings.push(binding);
            }
        }

        let cards = ctx.cards.clone();

        if let Ok(binding) = bind(&controller.aired, &view.aired_recently, move |episode| {
            let name = series.get(&episode.title_key).cloned().unwrap_or_default();

            cards.aired(&episode, &name)
        }) {
            bindings.push(Box::new(binding));
        }

        *controller.bindings.borrow_mut() = bindings;
        controller.connect(ui);

        let content = controller.focus.borrow().content();

        controller
            .focus
            .borrow_mut()
            .prefer(Target::row(content, controller.continue_row));
        controller.rebuild();
        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<HomeData>();
        let weak = Rc::downgrade(self);

        data.on_open_title(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.open_title(id);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_episode(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.resume(id);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_add_source(move |kind| {
            if let Some(controller) = weak.upgrade() {
                controller.add_source(kind);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_panel(move |panel| {
            if let Some(controller) = weak.upgrade() {
                controller.open_panel(panel);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_edit_layout(move |index, action| {
            if let Some(controller) = weak.upgrade() {
                controller.edit_layout(index, action);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_panel_action(move |index, action| {
            if let Some(controller) = weak.upgrade() {
                controller.panel_action(index, action);
            }
        });

        data.on_scrolled(|_, _| {});

        let backdrop = ui.global::<PageBackdrop>();
        let weak = Rc::downgrade(self);

        backdrop.on_hover(move |url| {
            if let Some(controller) = weak.upgrade() {
                controller.hover_backdrop(url.as_str());
            }
        });

        let weak = Rc::downgrade(self);

        backdrop.on_leave(move || {
            if let Some(controller) = weak.upgrade() {
                controller.leave_backdrop();
            }
        });

        let weak = Rc::downgrade(self);

        self.backdrop
            .rotate
            .start(TimerMode::Repeated, BACKDROP_ROTATION, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.rotate_backdrop();
                }
            });
    }

    fn hover_backdrop(self: &Rc<Self>, url: &str) {
        if url.is_empty() {
            return;
        }

        self.backdrop.hovered.replace(Some(url.to_owned()));
        self.ctx.cards.artwork.request(url, Kind::Banner);

        let weak = Rc::downgrade(self);

        self.backdrop
            .settle
            .start(TimerMode::SingleShot, BACKDROP_HOVER_SETTLE, move || {
                if let Some(controller) = weak.upgrade()
                    && let Some(url) = controller.backdrop.hovered.borrow().clone()
                {
                    controller.show_backdrop(&url);
                }
            });
    }

    fn leave_backdrop(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);

        self.backdrop
            .settle
            .start(TimerMode::SingleShot, BACKDROP_LEAVE_SETTLE, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.backdrop.hovered.replace(None);
                    controller.backdrop.rotate.restart();
                    controller.show_rotation();
                }
            });
    }

    fn rotate_backdrop(&self) {
        if self.backdrop.hovered.borrow().is_some() {
            return;
        }

        self.backdrop
            .rotation
            .set(self.backdrop.rotation.get().wrapping_add(1));
        self.show_rotation();
    }

    fn show_rotation(&self) {
        let candidates = self.backdrop_candidates();

        if candidates.is_empty() {
            return;
        }

        let index = self.backdrop.rotation.get() % candidates.len();

        self.ctx
            .cards
            .artwork
            .request(&candidates[(index + 1) % candidates.len()], Kind::Banner);
        self.show_backdrop(&candidates[index]);
    }

    fn backdrop_candidates(&self) -> Vec<String> {
        let mut candidates: Vec<String> = Vec::new();
        let wide = std::iter::once(&self.resume)
            .chain(self.rails.iter().map(|rail| &rail.wide))
            .flat_map(|model| {
                model
                    .rows()
                    .iter()
                    .map(|episode| episode.backdrop_url.to_string())
                    .collect::<Vec<_>>()
            });
        let posters = self.rails.iter().flat_map(|rail| {
            rail.model
                .rows()
                .iter()
                .map(|poster| poster.banner_url.to_string())
                .collect::<Vec<_>>()
        });

        for url in wide.chain(posters) {
            if !url.is_empty() && !candidates.contains(&url) {
                candidates.push(url);
            }
        }

        candidates
    }

    fn show_backdrop(&self, url: &str) {
        if *self.backdrop.shown.borrow() == url {
            return;
        }

        self.backdrop.shown.replace(url.to_owned());

        match self.ctx.cards.artwork.get(url) {
            Some(image) => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    show_banner(&ui.global::<HomeData>(), image);
                }
            }
            None => self.ctx.cards.artwork.request(url, Kind::Banner),
        }
    }

    fn add_source(self: &Rc<Self>, kind: i32) {
        match kind {
            ADD_SERVER => self
                .ctx
                .open(Page::Settings(akaru_app::SettingsTab::MediaServers)),
            CONNECT_ANILIST => self
                .ctx
                .open(Page::Settings(akaru_app::SettingsTab::ProfilesAndAccounts)),
            ADD_FOLDER => self.add_folder(),
            _ => {}
        }
    }

    fn add_folder(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(
            async move {
                let Some(directory) = picker::folder().await? else {
                    return Ok::<_, FolderError>(false);
                };

                app.add_library_root(directory).await?;

                Ok(true)
            },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(true) => controller.ctx.reset(Page::Home),
                    Ok(false) => {}
                    Err(error) => controller.ctx.toast(&format!("{error}.")),
                }
            },
        ));
    }

    fn display_layout(&self, data: &HomeData<'_>) {
        let layout = self.layout.borrow();
        let mut rows = layout
            .items()
            .iter()
            .filter(|item| item.visible)
            .map(|item| match item.row {
                TodayRow::ContinueWatching => HomeRail {
                    kind: 1,
                    row: i32::try_from(self.continue_row.0).unwrap_or_default(),
                    title: item.row.label().into(),
                    empty: "Start watching a title to pick up here.".into(),
                    episodes: ModelRc::from(self.resume.clone()),
                    ..Default::default()
                },
                TodayRow::AiringNext => HomeRail {
                    kind: 2,
                    title: item.row.label().into(),
                    empty: "No upcoming episodes. AniList schedule data is unavailable.".into(),
                    ..Default::default()
                },
                TodayRow::NextUp => self.server_rail(
                    RailKind::OnDeck,
                    item.row,
                    "No next episodes from your servers.",
                ),
                TodayRow::RecentlyAdded => self.server_rail(
                    RailKind::RecentlyAdded,
                    item.row,
                    "No recently added titles from your servers.",
                ),
            })
            .collect::<Vec<_>>();

        rows.extend(
            self.rails
                .iter()
                .filter(|rail| !matches!(rail.kind, RailKind::OnDeck | RailKind::RecentlyAdded))
                .map(|rail| self.poster_rail(rail, "")),
        );

        if self.no_sources {
            rows.clear();
        }

        data.set_rails(ModelRc::new(VecModel::from(rows)));
        data.set_layout_rows(menu_rows(layout.items().iter().map(|item| {
            (
                item.row.label(),
                if item.visible { "Shown" } else { "Hidden" },
            )
        })));
    }

    fn server_rail(&self, kind: RailKind, row: TodayRow, empty: &str) -> HomeRail {
        self.rails
            .iter()
            .find(|rail| rail.kind == kind)
            .map_or_else(
                || HomeRail {
                    title: row.label().into(),
                    empty: empty.into(),
                    ..Default::default()
                },
                |rail| self.poster_rail(rail, empty),
            )
    }

    fn poster_rail(&self, rail: &Rail, empty: &str) -> HomeRail {
        let rail_row = HomeRail {
            row: i32::try_from(rail.row.0).unwrap_or_default(),
            title: rail.title.as_str().into(),
            empty: empty.into(),
            ..Default::default()
        };

        if rail.is_wide() {
            HomeRail {
                kind: 1,
                episodes: ModelRc::from(rail.wide.clone()),
                ..rail_row
            }
        } else {
            HomeRail {
                posters: ModelRc::from(rail.model.clone()),
                ..rail_row
            }
        }
    }

    fn edit_layout(self: &Rc<Self>, index: i32, action: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let Some(profile) = self.ctx.app.active_profile() else {
            return;
        };

        if !self.begin_panel_work() {
            return;
        }

        let mut layout = self.layout.borrow().clone();

        match action {
            -1 => layout.move_row(index, index.saturating_sub(1)),
            1 => layout.move_row(index, index.saturating_add(1)),
            _ => layout.toggle(index),
        }

        let app = self.ctx.app.clone();
        let persisted = layout.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.set_today_layout(profile.id, persisted).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                controller.end_panel_work();

                match result {
                    Ok(()) => {
                        controller.layout.replace(layout);
                        if let Some(ui) = controller.ctx.ui.upgrade() {
                            controller.display_layout(&ui.global::<HomeData>());
                            controller.rebuild();
                        }
                    }
                    Err(error) => controller.ctx.toast(&error.to_string()),
                }
            },
        );
    }

    fn open_panel(self: &Rc<Self>, panel: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<HomeData>();

        if self.panel_busy.get() {
            return;
        }
        if data.get_panel() == panel {
            data.set_panel(0);
            return;
        }

        data.set_panel(panel);
        if panel == 2 {
            self.load_playlists();
        } else if panel == 3 {
            self.show_queue();
        }
    }

    fn begin_panel_work(&self) -> bool {
        if self.panel_busy.replace(true) {
            return false;
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<HomeData>().set_panel_busy(true);
        }

        true
    }

    fn end_panel_work(&self) {
        self.panel_busy.set(false);
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<HomeData>().set_panel_busy(false);
        }
    }

    fn load_playlists(self: &Rc<Self>) {
        if !self.begin_panel_work() {
            return;
        }

        self.playlist.replace(None);
        self.set_panel_rows(Vec::new(), "Loading playlists…", "");

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.server_playlists(None).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                controller.end_panel_work();

                match result {
                    Ok(playlists) => controller.set_panel_rows(
                        playlists
                            .into_iter()
                            .map(|list| QueueItem {
                                key: list.key,
                                title: list.name,
                            })
                            .collect(),
                        "No video playlists are available from your servers.",
                        "",
                    ),
                    Err(akaru_app::MediaError::Synthetic) => controller.set_panel_rows(
                        Vec::new(),
                        "Connect a server to browse its video playlists.",
                        "",
                    ),
                    Err(error) => controller.set_panel_rows(Vec::new(), &error.to_string(), ""),
                }
            },
        );
    }

    fn load_playlist(self: &Rc<Self>, key: TitleKey, title: String) {
        if !self.begin_panel_work() {
            return;
        }

        let app = self.ctx.app.clone();
        let request = key.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.server_playlist_items(request).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                controller.end_panel_work();

                match result {
                    Ok(items) => {
                        controller.playlist.replace(Some(key));
                        controller.set_panel_rows(
                            items,
                            "This playlist has no playable movies or episodes.",
                            &title,
                        );
                    }
                    Err(error) => controller.ctx.toast(&error.to_string()),
                }
            },
        );
    }

    fn play_playlist(self: &Rc<Self>, shuffle: bool) {
        let Some(key) = self.playlist.borrow().clone() else {
            return;
        };

        if !self.begin_panel_work() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.play_server_playlist(key, shuffle).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                controller.end_panel_work();

                match result {
                    Ok(item) => controller
                        .ctx
                        .open(Page::resume(item.key, Some(item.title))),
                    Err(error) => controller.ctx.toast(&error.to_string()),
                }
            },
        );
    }

    fn panel_action(self: &Rc<Self>, index: i32, action: i32) {
        if self.panel_busy.get() {
            return;
        }

        if index < 0 {
            self.panel_toolbar(action);
            return;
        }

        let Some(item) = usize::try_from(index)
            .ok()
            .and_then(|index| self.panel_keys.borrow().get(index).cloned())
        else {
            return;
        };

        if action == 0 && self.playlist.borrow().is_none() {
            self.load_playlist(item.key, item.title);
            return;
        }

        let result = match action {
            1 => self.ctx.app.play_next(item),
            2 => self.ctx.app.add_to_queue(item),
            _ => return,
        };

        match result {
            Ok(()) => self.ctx.toast(if action == 1 {
                "Will play next"
            } else {
                "Added to queue"
            }),
            Err(error) => self.ctx.toast(&error.to_string()),
        }
    }

    fn panel_toolbar(self: &Rc<Self>, action: i32) {
        match action {
            0 => self.load_playlists(),
            1 | 2 => self.play_playlist(action == 2),
            3 | 4 => {
                let result = if action == 3 {
                    self.ctx.app.shuffle_queue()
                } else {
                    self.ctx.app.clear_queue()
                };

                match result {
                    Ok(()) => self.show_queue(),
                    Err(error) => self.ctx.toast(&error.to_string()),
                }
            }
            _ => {}
        }
    }

    fn show_queue(&self) {
        match self.ctx.app.queued_items() {
            Ok(items) => self.set_panel_rows(items, "The play queue is empty.", ""),
            Err(error) => self.set_panel_rows(Vec::new(), &error.to_string(), ""),
        }
    }

    fn set_panel_rows(&self, items: Vec<QueueItem>, status: &str, title: &str) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<HomeData>();

        data.set_panel_rows(menu_rows(
            items.iter().map(|item| (item.title.as_str(), "")),
        ));
        data.set_panel_status(if items.is_empty() {
            status.into()
        } else {
            "".into()
        });
        data.set_playlist_title(title.into());
        self.panel_keys.replace(items);
    }

    fn open_title(&self, id: i32) {
        match self.ctx.cards.key(id) {
            Some(key) => self.ctx.open(Page::title(key)),
            None => self.ctx.toast("This title is not in the catalog"),
        }
    }

    fn resume(&self, id: i32) {
        let Some(key) = self.ctx.cards.key(id) else {
            return;
        };

        let row = std::iter::once(&self.resume)
            .chain(
                self.rails
                    .iter()
                    .filter(|rail| rail.is_wide())
                    .map(|rail| &rail.wide),
            )
            .find_map(|model| {
                model
                    .rows()
                    .iter()
                    .find(|episode| episode.id == id)
                    .map(|episode| episode.series.to_string())
            });

        if let Some(series) = row {
            self.ctx.open(Page::resume(key, Some(series)));
        } else {
            self.open_title(id);
        }
    }

    fn rebuild(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let mut rows = Vec::new();

        for item in self
            .layout
            .borrow()
            .items()
            .iter()
            .filter(|item| item.visible)
        {
            if item.row == TodayRow::ContinueWatching {
                rows.push(Row::new(
                    self.continue_row,
                    Flow::Horizontal,
                    focus::indexed(self.resume.len()),
                ));
            }

            let kind = match item.row {
                TodayRow::NextUp => RailKind::OnDeck,
                TodayRow::RecentlyAdded => RailKind::RecentlyAdded,
                _ => continue,
            };

            rows.extend(
                self.rails
                    .iter()
                    .filter(|rail| rail.kind == kind)
                    .map(focus_row),
            );
        }

        rows.extend(
            self.rails
                .iter()
                .filter(|rail| !matches!(rail.kind, RailKind::OnDeck | RailKind::RecentlyAdded))
                .map(focus_row),
        );
        rows.push(Row::new(
            self.aired_row,
            Flow::Horizontal,
            focus::indexed(self.aired.len()),
        ));

        let mut focus = self.focus.borrow_mut();

        if focus.set_rows(rows) {
            focus.sync(&ui);
        }

        drop(focus);

        let loaded = self.rails.iter().any(|rail| rail.len() > 0);

        if loaded && let Some(scroll) = self.pending_scroll.take() {
            ui.global::<HomeData>().set_scroll(scroll);
        }
    }

    fn id_at(&self, focus: Focus) -> Option<i32> {
        let index = focus::item_index(focus);

        if focus.row == self.continue_row {
            return self.resume.rows().get(index).map(|episode| episode.id);
        }

        if focus.row == self.aired_row {
            return self.aired.rows().get(index).map(|episode| episode.id);
        }

        self.rails
            .iter()
            .find(|rail| rail.row == focus.row)
            .and_then(|rail| rail.id_at(index))
    }

    fn plays(&self, focus: Focus) -> bool {
        focus.row == self.continue_row
            || self
                .rails
                .iter()
                .any(|rail| rail.row == focus.row && rail.is_wide())
    }
}

fn focus_row(rail: &Rail) -> Row {
    Row::new(rail.row, Flow::Horizontal, focus::indexed(rail.len()))
}

fn menu_rows<'a>(rows: impl Iterator<Item = (&'a str, &'a str)>) -> ModelRc<MenuRow> {
    ModelRc::new(VecModel::from(
        rows.enumerate()
            .map(|(index, (label, detail))| MenuRow {
                key: i32::try_from(index).unwrap_or_default(),
                label: label.into(),
                detail: detail.into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    ))
}

fn observed<T: Clone + 'static>(me: &Weak<HomeController>) -> Rc<DiffModel<T>> {
    let model = DiffModel::new();
    let weak = me.clone();

    model.observe(move |changes| {
        let structural = changes
            .iter()
            .any(|change| !matches!(change, crate::diff_model::RowChange::Changed { .. }));

        if structural && let Some(controller) = weak.upgrade() {
            controller.rebuild();
        }
    });

    model
}

impl Controller for HomeController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        match self.id_at(focus) {
            Some(id) => {
                if self.plays(focus) {
                    self.resume(id);
                } else {
                    self.open_title(id);
                }
                true
            }
            None => false,
        }
    }

    fn artwork(&self, url: &str, image: &Image) {
        install_episode_art(&self.resume, url, image);
        install_episode_art(&self.aired, url, image);

        for rail in &self.rails {
            install_poster_art(&rail.model, url, image);
            install_episode_art(&rail.wide, url, image);
        }

        if *self.backdrop.shown.borrow() == url
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            show_banner(&ui.global::<HomeData>(), image.clone());
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<HomeData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }

        self.pending_scroll.set(Some(saved.scroll));
        self.rebuild();
    }
}

pub(crate) fn show_banner(data: &HomeData<'_>, image: Image) {
    data.set_banner_glass(crate::frost::frosted_image(&image).unwrap_or_default());
    data.set_banner(image);
}
