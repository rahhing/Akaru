mod airing;
pub(crate) mod day;
mod renewal;
mod smart;

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    num::NonZeroUsize,
    rc::{Rc, Weak},
};

use akaru_app::{
    AniListScope, HomeLibrary, HomePageLayout, HomeSection, HomeView, LocalLibraryError, QueueItem,
    RailKind, ServerLibraryQuery, TitleKey, TodayRow, VectorDiff, ViewUpdate,
};
use akaru_focus::{Direction, Flow, Focus, Intent, Row, RowId, Target};
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{Context, Controller, Saved, backdrop::Backdrop};
use crate::{
    AppWindow, Episode, Form, HomeData, HomeRail, Ids, MenuRow, Poster, ShelfLanes, Styles,
    cards::{Fetch, install_episode_art, install_poster_art},
    diff_model::{DiffModel, bind},
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    picker::{self, PickerError},
    styles::{self, Move, Shelf, ShelfState, Stops},
};

struct Rail {
    row: RowId,
    kind: Option<RailKind>,
    library: Option<HomeLibrary>,
    empty: RefCell<String>,
    loading: Cell<bool>,
    failed: Cell<bool>,
    title: String,
    model: Rc<DiffModel<Poster>>,
    wide: Rc<DiffModel<Episode>>,
}

impl Rail {
    fn is_wide(&self) -> bool {
        self.kind == Some(RailKind::OnDeck)
    }

    fn settle(&self, empty: &str) {
        self.empty.replace(empty.to_owned());
        self.loading.set(false);
        self.failed.set(false);
    }

    fn fail(&self, message: &str) {
        self.settle(message);
        self.failed.set(true);
    }

    fn state(&self) -> ShelfState {
        if self.failed.get() {
            ShelfState::Retry
        } else if self.loading.get() {
            ShelfState::Loading
        } else {
            ShelfState::Ready
        }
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

const TOOL_PANELS: [i32; 6] = [5, 4, 2, 3, 6, 1];
const ADD_SERVER: i32 = 0;
const ADD_FOLDER: i32 = 1;
const CONNECT_ANILIST: i32 = 2;

#[derive(Debug, thiserror::Error)]
enum FolderError {
    #[error("couldn’t open the folder chooser. {0}")]
    Picker(#[from] PickerError),
    #[error("couldn’t add that folder. {0}")]
    Library(#[from] LocalLibraryError),
}

fn holds_no_files(ctx: &Context, folders_are_chosen: bool) -> bool {
    if folders_are_chosen {
        ctx.app.library_roots().is_ok_and(|roots| roots.is_empty())
    } else {
        ctx.app
            .local_library_inventory()
            .is_ok_and(|held| held.file_count == 0)
    }
}

fn has_anilist(ctx: &Context) -> bool {
    ctx.app
        .tracking()
        .and_then(|profile| profile.anilist_active_scope())
        .is_ok_and(|scope| scope == AniListScope::Account)
}

pub struct HomeController {
    airing: airing::State,
    day: day::State,
    smart: smart::State,
    renewal: renewal::State,
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    continue_row: RowId,
    aired_row: RowId,
    resume: Rc<DiffModel<Episode>>,
    layout: RefCell<HomePageLayout>,
    panel_busy: Cell<bool>,
    panel_keys: RefCell<Vec<QueueItem>>,
    playlist: RefCell<Option<TitleKey>>,
    rails: Vec<Rail>,
    shelves: Rc<DiffModel<HomeRail>>,
    aired: Rc<DiffModel<Episode>>,
    backdrop: Rc<Backdrop>,
    followed: Cell<Option<i32>>,
    pending_scroll: Cell<Option<f32>>,
    restored: Cell<bool>,
    libraries_task: RefCell<Option<tokio::task::AbortHandle>>,
    bindings: RefCell<Vec<Box<dyn Any>>>,
    no_sources: bool,
}

impl HomeController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        view: HomeView,
        failure: Option<String>,
        discover: &Rc<crate::shell::Shell>,
    ) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let layout = ctx.app.home_page_layout().unwrap_or_default();
        let series: HashMap<TitleKey, _> = view
            .trending
            .view()
            .snapshot()
            .iter()
            .map(|card| {
                (
                    card.key.clone(),
                    (card.title.clone(), card.watched, card.progress.clone()),
                )
            })
            .collect();
        let banner_url = view
            .hero
            .view()
            .snapshot()
            .front()
            .filter(|card| {
                card.episode.is_none() || card.watched || !super::backdrop::protecting(ctx)
            })
            .map(|card| ctx.cards.banner(card))
            .unwrap_or_default();
        let first_rail = ids.get_home_rail_row();
        let no_sources = ctx.app.servers().is_ok_and(|servers| servers.is_empty())
            && holds_no_files(ctx, ui.global::<Form>().get_picks_files());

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
            airing: airing::State::new(ctx, discover),
            day: day::State::new(),
            smart: smart::State::default(),
            renewal: renewal::State::new(view.rails.clone()),
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ids.get_home()),
                Exit::ToRail,
            )),
            continue_row: focus::row(ids.get_home_continue_row()),
            aired_row: focus::row(ids.get_home_aired_row()),
            resume: observed(me),
            layout: RefCell::new(layout.clone()),
            panel_busy: Cell::new(false),
            panel_keys: RefCell::new(Vec::new()),
            playlist: RefCell::new(None),
            rails: rails
                .iter()
                .map(|(row, kind, title, _)| Rail {
                    row: *row,
                    kind: Some(*kind),
                    library: None,
                    empty: RefCell::new(String::new()),
                    loading: Cell::new(false),
                    failed: Cell::new(false),
                    title: title.clone(),
                    model: observed(me),
                    wide: observed(me),
                })
                .chain(
                    layout
                        .items()
                        .iter()
                        .filter_map(|item| {
                            let HomeSection::Library { source, name } = &item.section else {
                                return None;
                            };
                            Some((source, name))
                        })
                        .enumerate()
                        .map(|(index, (source, name))| Rail {
                            row: focus::row(
                                first_rail + i32::try_from(rails.len() + index).unwrap_or_default(),
                            ),
                            kind: None,
                            library: Some(source.clone()),
                            title: name.clone(),
                            empty: RefCell::new("Loading this library…".to_owned()),
                            loading: Cell::new(true),
                            failed: Cell::new(false),
                            model: observed(me),
                            wide: observed(me),
                        }),
                )
                .collect(),
            shelves: DiffModel::new(),
            aired: observed(me),
            backdrop: Backdrop::new(
                ui,
                ctx.cards.artwork.clone(),
                |ui, image| show_banner(&ui.global::<HomeData>(), image),
                {
                    let me = me.clone();

                    move || {
                        me.upgrade()
                            .map_or_else(Vec::new, |home| home.backdrop_candidates())
                    }
                },
                {
                    let me = me.clone();
                    move |url| {
                        me.upgrade()
                            .map_or_else(crate::Slide::default, |home| home.spotlight_subject(url))
                    }
                },
            ),
            followed: Cell::new(None),
            pending_scroll: Cell::new(None),
            restored: Cell::new(false),
            libraries_task: RefCell::new(None),
            bindings: RefCell::new(Vec::new()),
            no_sources,
        });

        let data = ui.global::<HomeData>();
        let says_it_is_offline =
            !no_sources && ctx.app.is_offline_mode() && ui.global::<Form>().get_phone();

        let weak = Rc::downgrade(&controller);

        controller
            .backdrop
            .connect_home(ui, banner_url, move |url| {
                if let Some(home) = weak.upgrade() {
                    home.offer(url);
                }
            });
        data.set_actions_open(false);
        data.set_continue_watching(ModelRc::from(controller.resume.clone()));
        data.set_no_sources(no_sources);
        data.set_lists_connected(has_anilist(ctx));
        data.set_managed_layout(true);
        data.set_panel(0);
        data.set_offline(says_it_is_offline);
        data.set_status(
            if says_it_is_offline {
                "Offline mode is on. What is on your servers is left out.".to_owned()
            } else {
                failure.unwrap_or_default()
            }
            .into(),
        );
        controller.display_layout(&data);
        data.set_aired(ModelRc::from(controller.aired.clone()));
        data.set_scroll(0.0);
        data.set_lead_first(0);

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
            let info = series.get(&episode.title_key);
            let mut row = cards.aired(&episode, info.map_or("", |(name, _, _)| name.as_str()));

            if let Some((_, watched, progress)) = info {
                row.unseen &= !*watched
                    && !matches!(
                        (progress.as_ref().map(|p| &p.episode), &episode.reference),
                        (Some(akaru_app::EpisodeRef::Main { number: current }), akaru_app::EpisodeRef::Main { number }) if number < current
                    );
            }
            row
        }) {
            bindings.push(Box::new(binding));
        }

        *controller.bindings.borrow_mut() = bindings;
        controller.connect(ui);
        controller.connect_smart(ui);
        controller.connect_day(ui);

        let weak = Rc::downgrade(&controller);

        data.on_arranged(move || {
            if let Some(home) = weak.upgrade() {
                home.arranged();
            }
        });
        controller.connect_airing(ui);
        controller.load_libraries();
        controller.keep_current();
        controller.display_layout(&data);
        controller.backdrop.refresh();

        controller.rebuild();
        data.set_lead_visit(data.get_lead_visit().wrapping_add(1));
        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<HomeData>();
        let weak = Rc::downgrade(self);

        data.on_play(move || {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let id = ui.global::<HomeData>().get_play_id();
                if let Some(key) = controller.ctx.cards.key(id) {
                    let title = ui.global::<crate::BackdropSpotlightData>().get_item().title;

                    controller
                        .ctx
                        .open(Page::resume(key, Some(title.to_string())));
                } else {
                    controller.open_title(id);
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_feature_changed(move || {
            if let Some(controller) = weak.upgrade() {
                controller.rebuild();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_turn_lead(move || {
            if let Some(controller) = weak.upgrade() {
                controller.turn_lead();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_follow(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.follow(id);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_focus_moved(move |row, _| {
            if let Some(controller) = weak.upgrade() {
                controller.follow_focus(row);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_title(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.open_title(id);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_resting_on(move |row, index, by_pointer| {
            if let Some(controller) = weak.upgrade() {
                controller.rest_on(row, index, by_pointer);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_library(move |row| {
            if let Some(controller) = weak.upgrade() {
                controller.open_library(row);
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

        data.on_panel_action(move |index, action| {
            if let Some(controller) = weak.upgrade() {
                controller.panel_action(index, action);
            }
        });

        for style in styles::STYLES {
            (style.connect)(&self.ctx, ui);
        }
        data.on_scrolled(|_, _| {});
    }

    fn backdrop_candidates(&self) -> Vec<String> {
        let protect = super::backdrop::protecting(&self.ctx);
        let wide = std::iter::once(&self.resume)
            .chain(self.rails.iter().map(|rail| &rail.wide))
            .flat_map(|model| {
                model
                    .rows()
                    .iter()
                    .filter(|episode| !protect || !episode.unseen)
                    .filter(|episode| !self.ctx.cards.conceals(episode.id, &episode.series))
                    .map(|episode| episode.backdrop_url.to_string())
                    .collect::<Vec<_>>()
            });
        let posters = self.rails.iter().flat_map(|rail| {
            rail.model
                .rows()
                .iter()
                .filter(|poster| !self.ctx.cards.conceals(poster.id, &poster.title))
                .map(|poster| poster.banner_url.to_string())
                .collect::<Vec<_>>()
        });

        wide.chain(posters).collect()
    }

    fn episodes(&self) -> impl Iterator<Item = &Rc<DiffModel<Episode>>> {
        std::iter::once(&self.resume).chain(self.rails.iter().map(|rail| &rail.wide))
    }

    fn follow_focus(&self, row: i32) {
        let focus = self
            .focus
            .borrow()
            .focus()
            .filter(|focus| focus.row == focus::row(row));

        if let Some(id) = focus.and_then(|focus| self.id_at(focus)) {
            self.follow(id);
        }
    }

    fn follow(&self, id: i32) {
        if !self.backdrop.following() {
            return;
        }

        let protect = super::backdrop::protecting(&self.ctx);
        let episode = self
            .episodes()
            .chain(std::iter::once(&self.aired))
            .find_map(|model| {
                model
                    .rows()
                    .iter()
                    .find(|episode| episode.id == id)
                    .map(|episode| {
                        (!(protect && episode.unseen)
                            && !self.ctx.cards.conceals(episode.id, &episode.series))
                        .then(|| episode.backdrop_url.clone())
                    })
            });
        let url = match episode {
            Some(url) => url,
            None => self
                .rails
                .iter()
                .chain(self.smart.rails.borrow().iter())
                .chain(std::iter::once(&self.airing.rail))
                .find_map(|rail| {
                    rail.model
                        .rows()
                        .iter()
                        .find(|poster| {
                            poster.id == id && !self.ctx.cards.conceals(id, &poster.title)
                        })
                        .map(|poster| poster.banner_url.clone())
                }),
        };

        if let Some(url) = url {
            self.followed.set(Some(id));
            self.backdrop.follow(&url);
        }
    }

    fn spotlight_source(&self, url: &str) -> (Option<Episode>, Option<Poster>) {
        let protected = super::backdrop::protecting(&self.ctx);
        let followed = self.followed.get();

        let episode_where = |chosen: &dyn Fn(i32) -> bool| {
            self.episodes()
                .chain(self.backdrop.following().then_some(&self.aired))
                .find_map(|model| {
                    model
                        .rows()
                        .iter()
                        .find(|episode| {
                            episode.backdrop_url == url
                                && chosen(episode.id)
                                && !(protected && episode.unseen)
                                && !self.ctx.cards.conceals(episode.id, &episode.series)
                        })
                        .cloned()
                })
        };
        let poster_where = |chosen: &dyn Fn(i32) -> bool| {
            let smart = self.smart.rails.borrow();
            let followable = self
                .backdrop
                .following()
                .then(|| smart.iter().chain(std::iter::once(&self.airing.rail)));

            self.rails
                .iter()
                .chain(followable.into_iter().flatten())
                .find_map(|rail| {
                    rail.model
                        .rows()
                        .iter()
                        .find(|poster| {
                            poster.banner_url == url
                                && chosen(poster.id)
                                && !self.ctx.cards.conceals(poster.id, &poster.title)
                        })
                        .cloned()
                })
        };

        let is_followed = |id| followed == Some(id);
        let mut episode = episode_where(&is_followed);
        let mut poster = poster_where(&is_followed);

        if episode.is_none() && poster.is_none() {
            episode = episode_where(&|_| true);
            poster = poster_where(&|_| true);
        }

        (episode, poster)
    }

    fn offer(&self, url: &str) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<HomeData>();
        let (episode, poster) = self.spotlight_source(url);

        data.set_play_note(
            episode
                .as_ref()
                .map(episode_note)
                .unwrap_or_default()
                .into(),
        );
        if let Some(episode) = episode.as_ref() {
            data.set_play_id(episode.id);
            data.set_play_label(episode_action(episode).into());
        } else if let Some(poster) = poster.as_ref() {
            data.set_play_id(poster.id);
            data.set_play_label(
                if poster.progress > 0. && poster.action.starts_with("Resume") {
                    poster.action.clone()
                } else {
                    "Play".into()
                },
            );
        }
    }

    fn spotlight_subject(&self, url: &str) -> crate::Slide {
        let (episode, poster) = self.spotlight_source(url);
        let note = episode.as_ref().map(episode_note).unwrap_or_default();

        let slide = if let Some(poster) = poster {
            super::backdrop::poster_subject(&self.ctx, &poster)
        } else if let Some(episode) = episode {
            self.backdrop.episode_subject(&self.ctx, &episode)
        } else {
            crate::Slide::default()
        };

        crate::Slide {
            note: note.into(),
            ..slide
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
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
                }
            },
        ));
    }

    fn rail_for(&self, section: &HomeSection) -> Option<&Rail> {
        let kind = match section {
            HomeSection::Today(TodayRow::AiringNext) => return Some(&self.airing.rail),
            HomeSection::Today(TodayRow::NextUp) => RailKind::OnDeck,
            HomeSection::Today(TodayRow::RecentlyAdded) => RailKind::RecentlyAdded,
            HomeSection::Trending => RailKind::Trending,
            HomeSection::NewThisSeason => RailKind::NewThisSeason,
            HomeSection::Movies => RailKind::Movies,
            HomeSection::Library { source, .. } => {
                return self
                    .rails
                    .iter()
                    .find(|rail| rail.library.as_ref() == Some(source));
            }
            _ => return None,
        };
        self.rails.iter().find(|rail| rail.kind == Some(kind))
    }

    fn holds_nothing(&self, section: &HomeSection) -> bool {
        match section {
            HomeSection::Today(TodayRow::ContinueWatching) => self.resume.is_empty(),
            HomeSection::Today(TodayRow::NextUp | TodayRow::RecentlyAdded) => self
                .rail_for(section)
                .is_none_or(|rail| rail.model.is_empty() && rail.wide.is_empty()),
            _ => false,
        }
    }

    fn display_layout(&self, data: &HomeData<'_>) {
        let layout = self.layout.borrow();
        let unanswered = !data.get_status().is_empty();
        let is_offline = self.ctx.app.is_offline_mode();
        let when_empty = |reason: &'static str| {
            if is_offline {
                "Offline mode is on. This list needs your server."
            } else {
                reason
            }
        };

        data.set_backdrop_enabled(layout.backdrop);
        data.set_lead_continue(
            !self.no_sources
                && layout.items().iter().any(|item| {
                    item.visible
                        && matches!(item.section, HomeSection::Today(TodayRow::ContinueWatching))
                }),
        );

        let mut rows =
            layout
                .items()
                .iter()
                .filter(|item| item.visible)
                .filter(|item| !(unanswered && self.holds_nothing(&item.section)))
                .filter_map(|item| {
                    let section = &item.section;

                    if self.no_sources
                        && !matches!(
                            section,
                            HomeSection::Library { .. }
                                | HomeSection::AiredRecently
                                | HomeSection::Today(TodayRow::AiringNext)
                        )
                    {
                        return None;
                    }

                    let title: SharedString = section.label().into();
                    let missing = |empty: &str| HomeRail {
                        title: title.clone(),
                        empty: empty.into(),
                        ..Default::default()
                    };
                    match section {
                        HomeSection::Today(TodayRow::ContinueWatching) => Some(HomeRail {
                            kind: 1,
                            row: i32::try_from(self.continue_row.0).unwrap_or_default(),
                            title,
                            empty: when_empty("Start watching something and it shows up here.")
                                .into(),
                            episodes: ModelRc::from(self.resume.clone()),
                            ..Default::default()
                        }),
                        HomeSection::Today(TodayRow::AiringNext) => Some(self.airing_rail()),
                        HomeSection::AiredRecently => (!self.aired.is_empty()).then(|| HomeRail {
                            kind: 1,
                            row: i32::try_from(self.aired_row.0).unwrap_or_default(),
                            title,
                            episodes: ModelRc::from(self.aired.clone()),
                            ..Default::default()
                        }),
                        HomeSection::Today(TodayRow::NextUp) => {
                            let empty = when_empty("No next episodes on your servers.");
                            Some(self.rail_for(section).map_or_else(
                                || missing(empty),
                                |rail| self.poster_rail(rail, empty),
                            ))
                        }
                        HomeSection::Today(TodayRow::RecentlyAdded) => {
                            let empty = when_empty("Nothing new on your servers.");
                            Some(self.rail_for(section).map_or_else(
                                || missing(empty),
                                |rail| self.poster_rail(rail, empty),
                            ))
                        }
                        _ => self
                            .rail_for(section)
                            .map(|rail| self.poster_rail(rail, &rail.empty.borrow())),
                    }
                })
                .collect::<Vec<_>>();

        let insert = usize::from(
            rows.first()
                .is_some_and(|r| r.row as u64 == self.continue_row.0),
        );

        rows.splice(
            insert..insert,
            self.smart
                .rails
                .borrow()
                .iter()
                .map(|rail| self.poster_rail(rail, &rail.empty.borrow())),
        );

        if data.get_offline() {
            rows.retain(|rail| {
                rail.loading || rail.posters.row_count() > 0 || rail.episodes.row_count() > 0
            });
        }
        self.show_shelves(data, rows);
    }

    fn show_shelves(&self, data: &HomeData<'_>, rows: Vec<HomeRail>) {
        let shelves = ModelRc::from(self.shelves.clone());
        let changes = shelf_changes(&self.shelves.rows(), rows);

        self.shelves.apply(ViewUpdate::Diffs(changes));
        if data.get_rails() != shelves {
            data.set_rails(shelves);
        }
    }

    fn load_libraries(self: &Rc<Self>) {
        let mut remote = Vec::new();

        for (index, rail) in self.rails.iter().enumerate() {
            let Some(source) = &rail.library else {
                continue;
            };

            if !self.layout.borrow().items().iter().any(|item| item.visible
                && matches!(&item.section, HomeSection::Library { source: pinned, .. } if source == pinned))
            {
                continue;
            }
            match source {
                HomeLibrary::Local(id) => {
                    if let Some(shelf) = super::libraries::Shelf::find(id) {
                        let library = self.ctx.app.library(akaru_app::LibraryQuery {
                            page_size: Some(20),
                            ..shelf.query()
                        });

                        self.bind_library(rail, library);
                    } else {
                        rail.settle("This library no longer exists.");
                    }
                }
                HomeLibrary::Server { server, library } => {
                    if self.ctx.is_offline() {
                        rail.settle("Offline mode is on. This library needs your server.");
                    } else {
                        remote.push((index, server.clone(), library.clone()));
                    }
                }
            }
        }
        if remote.is_empty() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        *self.libraries_task.borrow_mut() = Some(self.ctx.spawn(
            async move {
                stream::iter(remote)
                    .map(|(index, server, library)| {
                        let app = app.clone();
                        async move {
                            let query = ServerLibraryQuery {
                                page_size: Some(20),
                                ..Default::default()
                            };
                            let collection = app.server_library(server, library, query).await;
                            (index, collection)
                        }
                    })
                    .buffer_unordered(3)
                    .collect::<Vec<_>>()
                    .await
            },
            move |results| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                for (index, collection) in results {
                    let rail = &controller.rails[index];
                    match collection {
                        Ok(collection) => controller.bind_library(rail, collection),
                        Err(error) => {
                            crate::pages::notice::report(&rail.title, &error);
                            rail.fail("Couldn’t load this library");
                        }
                    }
                }
                if let Some(ui) = controller.ctx.ui.upgrade() {
                    controller.display_layout(&ui.global::<HomeData>());
                    controller.rebuild();
                }
            },
        ));
    }

    fn bind_library(&self, rail: &Rail, collection: akaru_app::CollectionView) {
        let cards = self.ctx.cards.clone();

        if let Ok(binding) = bind(&rail.model, collection.view(), move |card| {
            cards.poster(&card, Fetch::Now)
        }) {
            self.bindings.borrow_mut().push(Box::new(binding));
        }
        rail.settle("This library is empty.");
    }

    fn poster_rail(&self, rail: &Rail, empty: &str) -> HomeRail {
        let rail_row = HomeRail {
            kind: if rail.library.is_some() { 3 } else { 0 },
            row: i32::try_from(rail.row.0).unwrap_or_default(),
            title: rail.title.as_str().into(),
            empty: empty.into(),
            loading: rail.loading.get(),
            failed: rail.failed.get(),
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

    fn open_panel(self: &Rc<Self>, panel: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<HomeData>();

        if self.panel_busy.get() {
            return;
        }
        if panel == 1 {
            self.ctx.open(Page::Settings(akaru_app::SettingsTab::Home));
            return;
        }
        if data.get_panel() == panel {
            data.set_panel(0);
            return;
        }

        data.set_panel(panel);
        ui.global::<Styles>().set_focused(-1);
        if panel == 2 {
            self.load_playlists();
        } else if panel == 3 {
            self.show_queue();
        } else if panel == 4 || panel == 5 {
            self.start_smart(panel);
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
                        "There are no video playlists on your servers.",
                        "",
                    ),
                    Err(akaru_app::MediaError::Synthetic) => controller.set_panel_rows(
                        Vec::new(),
                        "Connect a media server to see its playlists.",
                        "",
                    ),
                    Err(error) => {
                        controller.set_panel_rows(Vec::new(), &crate::text::explain(&error), "")
                    }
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
                            "This playlist has nothing to play.",
                            &title,
                        );
                    }
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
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
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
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

        if self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<HomeData>().get_panel() >= 4)
        {
            self.ctx.open(Page::title(item.key));
            return;
        }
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
                "Plays next"
            } else {
                "Added to queue"
            }),
            Err(error) => self.ctx.toast(&crate::text::explain(&error)),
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
                    Err(error) => self.ctx.toast(&crate::text::explain(&error)),
                }
            }
            _ => {}
        }
    }

    fn show_queue(&self) {
        match self.ctx.app.queued_items() {
            Ok(items) => self.set_panel_rows(items, "The queue is empty.", ""),
            Err(error) => self.set_panel_rows(Vec::new(), &crate::text::explain(&error), ""),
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

    fn rest_on(&self, row: i32, index: i32, by_pointer: bool) {
        let (Some(ui), Ok(mut focus), Ok(index)) = (
            self.ctx.ui.upgrade(),
            self.focus.try_borrow_mut(),
            usize::try_from(index),
        ) else {
            return;
        };

        let target = Target::item(focus.content(), focus::row(row), focus::key(index));

        focus.remember(target);

        if by_pointer && focus.focus_on(target).is_some() {
            focus.sync(&ui);
        }
    }

    fn open_library(&self, row: i32) {
        let row = focus::row(row);
        let source = self
            .rails
            .iter()
            .find(|rail| rail.row == row)
            .and_then(|rail| rail.library.as_ref());
        match source {
            Some(HomeLibrary::Local(id)) => self.ctx.open(Page::library(id.as_str())),
            Some(HomeLibrary::Server { server, library }) => self.ctx.open(Page::Library {
                server: server.clone(),
                library: library.clone(),
            }),
            None => {}
        }
    }

    fn open_focused(&self, ui: &AppWindow) -> bool {
        let focused = self.focus.borrow().focus();

        let title = focused.and_then(|focus| {
            if focus.row == focus::row(ui.global::<HomeData>().get_feature_row()) {
                Some(ui.global::<crate::BackdropSpotlightData>().get_item().id)
            } else {
                self.id_at(focus)
            }
        });

        if let Some(id) = title {
            self.open_title(id);
        }

        title.is_some()
    }

    fn open_title(&self, id: i32) {
        match self.ctx.cards.key(id) {
            Some(key) => self.ctx.open(Page::title(key)),
            None => self.ctx.toast("Couldn’t find this title"),
        }
    }

    fn resume(&self, id: i32) {
        let resumed = std::iter::once(&self.resume)
            .chain(
                self.rails
                    .iter()
                    .filter(|rail| rail.is_wide())
                    .map(|rail| &rail.wide),
            )
            .any(|model| self.ctx.resume(id, model));

        if !resumed && self.ctx.cards.key(id).is_some() {
            self.open_title(id);
        }
    }

    fn stops(&self, ui: &AppWindow) -> Stops {
        let mut shelves = Vec::new();

        for item in self
            .layout
            .borrow()
            .items()
            .iter()
            .filter(|item| item.visible)
        {
            if self.no_sources
                && !matches!(
                    item.section,
                    HomeSection::Library { .. }
                        | HomeSection::AiredRecently
                        | HomeSection::Today(TodayRow::AiringNext)
                )
            {
                continue;
            }

            let row = match item.section {
                HomeSection::Today(TodayRow::ContinueWatching) => Some(Row::new(
                    self.continue_row,
                    Flow::Horizontal,
                    focus::indexed(self.resume.len()),
                )),
                HomeSection::AiredRecently => Some(Row::new(
                    self.aired_row,
                    Flow::Horizontal,
                    focus::indexed(self.aired.len()),
                )),
                HomeSection::Today(TodayRow::AiringNext) if self.airing.retry.get() => Some(
                    Row::new(self.airing.rail.row, Flow::Horizontal, focus::indexed(1)),
                ),
                _ => self.rail_for(&item.section).map(focus_row),
            };

            let state = match item.section {
                HomeSection::Today(TodayRow::AiringNext) if self.airing.retry.get() => {
                    ShelfState::Retry
                }
                _ => self
                    .rail_for(&item.section)
                    .map_or(ShelfState::Ready, Rail::state),
            };

            shelves.extend(row.map(|row| Shelf {
                section: Some(item.section.clone()),
                row,
                state,
            }));
        }

        let insert = usize::from(
            shelves
                .first()
                .is_some_and(|shelf| shelf.row.id == self.continue_row),
        );

        shelves.splice(
            insert..insert,
            self.smart.rails.borrow().iter().map(|rail| Shelf {
                section: None,
                row: focus_row(rail),
                state: rail.state(),
            }),
        );

        let data = ui.global::<HomeData>();
        let featured = data.get_backdrop_enabled()
            && !ui
                .global::<crate::BackdropSpotlightData>()
                .get_item()
                .title
                .is_empty();
        let chrome = |id, count| Row::new(focus::row(id), Flow::Horizontal, focus::indexed(count));

        Stops {
            feature: featured.then(|| chrome(data.get_feature_row(), 2)),
            tools: (!self.no_sources).then(|| chrome(data.get_actions_row(), 1)),
            shelves,
            lead: usize::try_from(data.get_lead_count()).unwrap_or_default(),
            lead_first: usize::try_from(data.get_lead_first()).unwrap_or_default(),
            lanes: shelf_lanes(ui),
            day: self.day_rows(ui),
        }
    }

    fn turn_lead(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<HomeData>();
        let next = data.get_lead_first() + data.get_lead_count();
        let first = if usize::try_from(next).is_ok_and(|next| next < self.resume.len()) {
            next
        } else {
            0
        };

        data.set_lead_first(first);
        self.rebuild();

        let mut focus = self.focus.borrow_mut();

        if focus
            .focus()
            .is_some_and(|current| current.row == self.continue_row)
        {
            let target = Target::item(focus.content(), self.continue_row, focus::key_of(first));

            focus.focus_on(target);
            focus.sync(&ui);
        }
    }

    fn style_key(&self, ui: &AppWindow, intent: Intent) {
        let styles = ui.global::<Styles>();
        let offered: Vec<_> = styles::offered(ui.global::<Form>().get_phone()).collect();
        let count = offered.len() as i32;
        let columns = styles.get_columns();
        let focused = styles.get_focused();
        let shown = offered
            .iter()
            .position(|style| style.key == styles::shown(ui).key)
            .unwrap_or_default() as i32;

        match intent {
            Intent::Move(_) if focused < 0 => styles.set_focused(shown),
            Intent::Move(direction) => {
                styles.set_focused(next_tile(focused, direction, columns, count));
            }
            Intent::Activate if focused >= 0 => {
                styles.invoke_choose(offered[focused as usize].key.into());
            }
            _ => {}
        }
    }

    fn shows_continue_watching(&self) -> bool {
        self.layout.borrow().items().iter().any(|item| {
            item.visible && item.section == HomeSection::Today(TodayRow::ContinueWatching)
        })
    }

    fn arranged(self: &Rc<Self>) {
        self.follow_the_style();
        self.rebuild();
    }

    fn rebuild(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let style = styles::shown(&ui);

        let tools = focus::row(ui.global::<HomeData>().get_actions_row());
        let rows = (style.order)(self.stops(&ui));
        let filled = |row: &&Row| row.id != tools && !row.items.is_empty();

        let opening = rows
            .iter()
            .filter(filled)
            .find(|row| row.id == self.continue_row)
            .or_else(|| rows.iter().find(filled))
            .map(|row| row.id);

        self.backdrop.set_following(style.follows);

        let mut focus = self.focus.borrow_mut();

        let content = focus.content();
        let mut moved = focus.set_rows(rows);

        if let Some(row) = opening.filter(|_| !self.restored.get()) {
            moved |= focus.prefer(Target::row(content, row));
        }

        if moved {
            focus.sync(&ui);
        }

        drop(focus);

        let loaded = self.airing.rail.len() > 0 || self.rails.iter().any(|rail| rail.len() > 0);

        if loaded && let Some(scroll) = self.pending_scroll.take() {
            ui.global::<HomeData>().set_scroll(scroll);
        }
    }

    fn id_at(&self, focus: Focus) -> Option<i32> {
        self.id_in(focus.row, focus::item_index(focus))
    }

    fn id_in(&self, row: RowId, index: usize) -> Option<i32> {
        if row == self.airing.rail.row && self.shows_day() {
            return self.day.id_at(index);
        }

        if row == self.continue_row {
            return self.resume.rows().get(index).map(|episode| episode.id);
        }

        if row == self.aired_row {
            return self.aired.rows().get(index).map(|episode| episode.id);
        }

        self.rails
            .iter()
            .chain(self.smart.rails.borrow().iter())
            .chain(std::iter::once(&self.airing.rail))
            .find(|rail| rail.row == row)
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

fn shelf_changes(shown: &[HomeRail], next: Vec<HomeRail>) -> Vec<VectorDiff<HomeRail>> {
    let same =
        |(left, right): &(&HomeRail, &HomeRail)| left.row == right.row && left.title == right.title;
    let shared = shown.len().min(next.len());
    let head = shown.iter().zip(&next).take_while(same).count();

    let tail = shown
        .iter()
        .rev()
        .zip(next.iter().rev())
        .take(shared - head)
        .take_while(same)
        .count();
    let removed = head..shown.len() - tail;
    let inserted = head..next.len() - tail;

    let mut changes = removed
        .clone()
        .rev()
        .map(|index| VectorDiff::Remove { index })
        .collect::<Vec<_>>();

    for (index, value) in next.into_iter().enumerate() {
        let previous = if index < inserted.end {
            index
        } else {
            index - inserted.end + removed.end
        };

        if inserted.contains(&index) {
            changes.push(VectorDiff::Insert { index, value });
        } else if shown[previous] != value {
            changes.push(VectorDiff::Set { index, value });
        }
    }
    changes
}

fn episode_note(episode: &Episode) -> String {
    if episode.progress <= 0. {
        return String::new();
    }

    let place = match (episode.season, episode.episode) {
        (_, ..=0) => "",
        (..=0, number) => &format!("E{number}"),
        (season, number) => &format!("S{season} E{number}"),
    };

    ["Continue", place, episode.left.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn episode_action(episode: &Episode) -> String {
    if episode.progress <= 0. {
        "Play".into()
    } else if episode.episode <= 0 {
        "Resume".into()
    } else if episode.season <= 0 {
        format!("Resume episode {}", episode.episode)
    } else {
        format!("Resume S{} E{}", episode.season, episode.episode)
    }
}

pub(super) fn step(
    page: &RefCell<PageFocus>,
    ui: &AppWindow,
    direction: Direction,
) -> Option<bool> {
    let style = styles::shown(ui);
    let mut focus = page.borrow_mut();

    let current = focus
        .focus()
        .filter(|current| current.section == focus.content())?;

    match (style.step)(focus.rows(), current, direction) {
        Move::Usual => None,
        Move::Stay => Some(true),
        Move::Enter(row, index) => {
            focus.enter(ui, row, index);
            Some(true)
        }
        Move::Leave => {
            focus.leave(ui, direction);
            Some(true)
        }
        Move::To(row, index) => {
            let target = Target::item(focus.content(), row, focus::key(index));

            focus.focus_on(target);
            focus.sync(ui);
            Some(true)
        }
    }
}

pub(super) fn shelf_lanes(ui: &AppWindow) -> Option<(RowId, NonZeroUsize)> {
    let data = ui.global::<ShelfLanes>();
    let lanes = usize::try_from(data.get_count())
        .ok()
        .and_then(NonZeroUsize::new)?;

    (lanes.get() > 1).then(|| (focus::row(data.get_row()), lanes))
}

fn focus_row(rail: &Rail) -> Row {
    let len = if rail.failed.get() { 1 } else { rail.len() };

    Row::new(rail.row, Flow::Horizontal, focus::indexed(len))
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
            controller.refresh_smart();
            controller.backdrop.refresh();
            if let Some(ui) = controller.ctx.ui.upgrade() {
                controller.display_layout(&ui.global::<HomeData>());
            }
            controller.rebuild();
        }
    });

    model
}

impl Controller for HomeController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn title_preview(&self, id: akaru_app::AniListId) -> Option<akaru_app::Card> {
        self.airing.preview(id)
    }

    fn concealed_changed(&self) {
        self.backdrop.reconsider();
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let home = ui.global::<HomeData>();
        let intent = pressed.routed().intent?;

        if home.get_actions_open() {
            let index = home.get_action_index();

            match intent {
                Intent::Move(Direction::Up) => home.set_action_index((index + 5) % 6),
                Intent::Move(Direction::Down) => home.set_action_index((index + 1) % 6),
                Intent::Activate => {
                    home.set_actions_open(false);
                    home.invoke_open_panel(TOOL_PANELS[index as usize]);
                }
                Intent::Back | Intent::Dismiss | Intent::Menu => home.set_actions_open(false),
                _ => {}
            }
            return Some(true);
        }
        if home.get_panel() != 0 && matches!(intent, Intent::Back | Intent::Dismiss) {
            home.invoke_open_panel(home.get_panel());
            return Some(true);
        }
        if home.get_panel() == ui.global::<Styles>().get_panel() {
            self.style_key(ui, intent);
            return Some(true);
        }
        if home.get_panel() != 0 {
            return Some(false);
        }

        let state = ui.global::<crate::FocusState>();

        if !state.get_visible() || state.get_section() != ui.global::<Ids>().get_home() {
            return None;
        }
        if intent == Intent::Menu {
            return self.open_focused(ui).then_some(true);
        }
        if let Intent::Move(direction) = intent
            && let Some(handled) = step(&self.focus, ui, direction)
        {
            return Some(handled);
        }
        if state.get_row() != home.get_feature_row() {
            return None;
        }

        let direction = match intent {
            Intent::Move(Direction::Left) if state.get_index() == 0 => -1,
            Intent::Move(Direction::Right) if state.get_index() == 1 => 1,
            _ => return None,
        };
        let feature = ui.global::<crate::BackdropSpotlightData>();
        let count = feature.get_count();

        if count <= 1 {
            return None;
        }
        feature.invoke_choose((feature.get_index() + direction).rem_euclid(count));
        Some(true)
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        let home = ui.global::<HomeData>();

        if focus.row == focus::row(home.get_feature_row()) {
            if focus::item_index(focus) == 0 {
                home.invoke_play();
            } else {
                self.open_title(ui.global::<crate::BackdropSpotlightData>().get_item().id);
            }
            return true;
        }
        if focus.row == focus::row(home.get_actions_row()) {
            home.set_action_index(0);
            home.set_actions_open(true);
            return true;
        }
        if focus.row == self.airing.rail.row && self.airing.retry.get() {
            ui.global::<HomeData>().invoke_retry_airing();
            return true;
        }
        if self.opens_the_schedule(ui, focus) {
            self.ctx.open(Page::Schedule);
            return true;
        }
        if (styles::shown(ui).activate)(ui, focus) {
            return true;
        }
        if focus.row == self.continue_row && focus::item_index(focus) == self.resume.len() {
            self.turn_lead();
            return true;
        }
        if self
            .rails
            .iter()
            .any(|rail| rail.row == focus.row && rail.failed.get())
        {
            self.ctx.reload();
            return true;
        }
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

    fn leave(&self) {
        self.airing.stop();
        self.day.stop();
        self.renewal.stop();
        if let Some(task) = self.libraries_task.borrow_mut().take() {
            task.abort();
        }
    }

    fn artwork(&self, url: &str, image: &Image) {
        install_episode_art(&self.resume, url, image);
        install_episode_art(&self.aired, url, image);
        install_poster_art(&self.airing.rail.model, url, image);
        self.day.artwork(url, image);

        for rail in self.rails.iter().chain(self.smart.rails.borrow().iter()) {
            install_poster_art(&rail.model, url, image);
            install_episode_art(&rail.wide, url, image);
        }

        self.backdrop.artwork(url, image);
        if let Some(ui) = self.ctx.ui.upgrade() {
            (styles::shown(&ui).artwork)(&ui, url, image);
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
            self.restored.set(true);
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }

        self.pending_scroll.set(Some(saved.scroll));
        self.rebuild();
    }
}

pub(crate) fn show_banner(data: &HomeData<'_>, image: Image) {
    data.set_banner(image);
}

fn next_tile(focused: i32, direction: Direction, columns: i32, count: i32) -> i32 {
    let next = focused
        + match direction {
            Direction::Left => -1,
            Direction::Right => 1,
            Direction::Up => -columns,
            Direction::Down => columns,
        };

    if (0..count).contains(&next) {
        next
    } else {
        focused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(row: i32, title: &str, empty: &str) -> HomeRail {
        HomeRail {
            row,
            title: title.into(),
            empty: empty.into(),
            ..Default::default()
        }
    }

    fn check(shown: Vec<HomeRail>, next: Vec<HomeRail>, changes: usize) {
        let model = DiffModel::new();

        model.apply(ViewUpdate::Snapshot(shown.into_iter().collect()));

        let diffs = shelf_changes(&model.rows(), next.clone());

        assert_eq!(diffs.len(), changes);

        model.apply(ViewUpdate::Diffs(diffs));

        assert!(model.rows().iter().eq(next.iter()));
    }

    #[test]
    fn shelves_change_in_place() {
        let shelves = || {
            vec![
                shelf(1, "Continue watching", ""),
                shelf(2, "Movies", ""),
                shelf(3, "Airing next", ""),
            ]
        };
        let without_movies = vec![
            shelf(1, "Continue watching", ""),
            shelf(3, "Airing next", ""),
        ];
        let mut refreshed = shelves();

        refreshed[1].empty = "Nothing here yet.".into();

        let mut renamed = shelves();

        renamed[1].title = "Films".into();

        check(shelves(), shelves(), 0);
        check(shelves(), refreshed, 1);
        check(shelves(), without_movies.clone(), 1);
        check(without_movies, shelves(), 1);
        check(shelves(), renamed, 2);
        check(Vec::new(), shelves(), 3);
        check(shelves(), Vec::new(), 3);
    }

    #[test]
    fn the_arrows_reach_every_style_and_stop_at_the_edges() {
        let (columns, count) = (3, 8);

        let walk = |from, direction| next_tile(from, direction, columns, count);

        assert_eq!(walk(0, Direction::Right), 1);
        assert_eq!(walk(2, Direction::Right), 3);
        assert_eq!(walk(4, Direction::Down), 7);
        assert_eq!(walk(4, Direction::Up), 1);

        assert_eq!(walk(0, Direction::Left), 0);
        assert_eq!(walk(1, Direction::Up), 1);
        assert_eq!(walk(5, Direction::Down), 5);
        assert_eq!(walk(7, Direction::Right), 7);
    }
}
