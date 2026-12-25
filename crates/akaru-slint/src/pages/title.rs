mod alerts;
mod episodes;
mod streaming;
pub(crate) mod watch_order;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    num::NonZeroUsize,
    rc::{Rc, Weak},
};

use akaru_app::{
    ActionOutcome, AnimeQuery, Availability, Card, CopyLocation, EnqueueOutcome, EpisodeCard,
    EpisodeCopy, EpisodeRef, ItemAction, LoadPolicy, MediaAction, ServerSeason, SourcePin,
    TitleKey, TitleKind, TitleView, View, streaming::StreamingSource,
};
use akaru_focus::{Flow, Focus, Row, RowId, Target};
pub use episodes::episode_columns;
pub(crate) use episodes::watched_episode;
use episodes::{episode_key, is_watched, place_label, set_copies};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{
    Context, Controller, Saved,
    downloads::live::{LiveDownloads, Transfer},
    logical_width,
    player::Shelf,
};
use crate::{
    ActionItem, AppWindow, DownloadPhase, Episode, EpisodeRow, EpisodeSourceRow, FieldFocus, Ids,
    MenuIcon, Motion, SeasonPill, ShownTitle, StreamingData, TitleData, TitleForms, TitleHeader,
    TitlePersonRow,
    artwork::Kind,
    cards::{episode_label, fraction},
    diff_model::{Binding, DiffModel, RowChange, bind},
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::{Page, PlayRequest},
};

const PLAY_KEY: i32 = 0;
const WATCHED_KEY: i32 = 2;
const LIST_KEY: i32 = 3;
const DOWNLOAD_KEY: i32 = 4;
const REQUEST_KEY: i32 = 6;
const TOGETHER_KEY: i32 = 7;
const AUTO_DOWNLOADER_KEY: i32 = 31;
const WATCH_ORDER_KEY: i32 = 33;
const PRIVACY_KEY: i32 = 35;
const SYNOPSIS_KEY: i32 = 36;
const MORE_KEY: i32 = 37;
const UP_NEXT: usize = 4;
const EPISODES: i32 = 0;
const RELATED: i32 = 1;
const CHARACTERS: i32 = 2;
const TRAILERS: i32 = 3;
const SOURCE_BUTTON: i32 = 5;

fn toolbar_keys(
    playable: bool,
    download: bool,
    privacy: bool,
    expanded_copy: bool,
) -> impl Iterator<Item = i32> {
    [
        expanded_copy.then_some(SYNOPSIS_KEY),
        playable.then_some(PLAY_KEY),
        download.then_some(DOWNLOAD_KEY),
        Some(LIST_KEY),
        privacy.then_some(PRIVACY_KEY),
        Some(MORE_KEY),
    ]
    .into_iter()
    .flatten()
}

fn order_rows(rows: &mut [Row], order: &[i32]) {
    rows.sort_by_key(|row| {
        order
            .iter()
            .position(|listed| focus::row(*listed) == row.id)
            .unwrap_or(order.len())
    });
}

fn primary_label(
    movie: bool,
    season: Option<u32>,
    episode: &EpisodeRef,
    resume: bool,
    revisit: bool,
) -> String {
    if revisit {
        return "Watch again".into();
    }
    if !resume {
        return "Play".into();
    }
    match (movie, season, episode) {
        (false, Some(season), EpisodeRef::Main { number }) => format!("Resume S{season} E{number}"),
        (false, None, EpisodeRef::Main { number }) => format!("Resume episode {number}"),
        _ => "Resume".into(),
    }
}

fn display_source(name: &str) -> String {
    match name.rsplit_once(" · ") {
        Some((server, backend @ ("Plex" | "Jellyfin" | "Emby"))) => format!("{backend} · {server}"),
        _ => name.to_owned(),
    }
}

pub fn action_key(action: &MediaAction) -> Option<i32> {
    match action {
        MediaAction::MarkWatched { .. } | MediaAction::MarkUnwatched { .. } => Some(WATCHED_KEY),
        MediaAction::AddToList { .. } => Some(LIST_KEY),
        MediaAction::Download { .. } => Some(DOWNLOAD_KEY),
        MediaAction::Request { .. } => Some(REQUEST_KEY),
        MediaAction::ShareToWatchTogether { .. } => Some(TOGETHER_KEY),
        MediaAction::OpenTitle { .. }
        | MediaAction::Play { .. }
        | MediaAction::Match { .. }
        | MediaAction::Delete { .. } => None,
    }
}

pub(super) fn action_icon(key: i32) -> MenuIcon {
    match key {
        WATCHED_KEY => MenuIcon::Done,
        REQUEST_KEY => MenuIcon::Request,
        TOGETHER_KEY => MenuIcon::Together,
        AUTO_DOWNLOADER_KEY => MenuIcon::Download,
        _ => MenuIcon::Open,
    }
}

fn action_label(action: &MediaAction) -> &'static str {
    match action {
        MediaAction::MarkWatched { .. } => mark_label(true),
        MediaAction::MarkUnwatched { .. } => mark_label(false),
        MediaAction::AddToList { .. } => "Add to list",
        MediaAction::Download { .. } => "Download",
        MediaAction::Request { .. } => "Request",
        MediaAction::ShareToWatchTogether { .. } => "Watch together",
        MediaAction::OpenTitle { .. } => "Open",
        MediaAction::Play { .. } => "Play",
        MediaAction::Match { .. } => "Match",
        MediaAction::Delete { .. } => "Delete",
    }
}

pub(super) fn mark_label(watched: bool) -> &'static str {
    if watched {
        "Mark as watched"
    } else {
        "Mark as unwatched"
    }
}

pub(super) fn marked(watched: bool) -> &'static str {
    if watched {
        "Marked as watched"
    } else {
        "Marked as unwatched"
    }
}

fn queued(outcomes: &[EnqueueOutcome]) -> String {
    added_to_downloads(outcomes.iter().filter(|outcome| outcome.is_new()).count())
}

fn added_to_downloads(added: usize) -> String {
    match added {
        0 => "Already in Downloads".to_owned(),
        1 => "Added to Downloads".to_owned(),
        _ => format!("Queued {added} downloads"),
    }
}

fn set_date(row: &mut EpisodeRow, dates: &HashMap<u32, String>) -> bool {
    if let Some(date) = dates.get(&(row.number as u32))
        && row.label.starts_with("Episode ")
    {
        row.date = date.as_str().into();
        return true;
    }
    false
}

pub struct TitleController {
    ctx: Rc<Context>,
    me: Weak<Self>,
    focus: RefCell<PageFocus>,
    key: TitleKey,
    card: RefCell<Card>,
    base_header: RefCell<TitleHeader>,
    actions: RefCell<Vec<ItemAction>>,
    action_items: Rc<VecModel<ActionItem>>,
    up_next: Rc<VecModel<Episode>>,
    characters: Rc<VecModel<TitlePersonRow>>,
    season_items: Rc<VecModel<SeasonPill>>,
    related: Rc<VecModel<TitlePersonRow>>,
    destinations: RefCell<Vec<TitleKey>>,
    related_task: RefCell<Option<tokio::task::AbortHandle>>,
    dates_task: RefCell<Option<tokio::task::AbortHandle>>,
    dates: Rc<RefCell<HashMap<u32, String>>>,
    presentation_task: RefCell<Option<tokio::task::AbortHandle>>,
    season_task: RefCell<Option<tokio::task::AbortHandle>>,
    trailer_task: RefCell<Option<tokio::task::AbortHandle>>,
    trailers: RefCell<Vec<akaru_app::Trailer>>,
    trailers_row: RowId,
    tracked_episode_count: Cell<Option<u32>>,
    episodes: Rc<DiffModel<EpisodeRow>>,
    all_episodes: View<EpisodeCard>,
    seasons: RefCell<Vec<ServerSeason>>,
    season: Cell<usize>,
    binding: RefCell<Option<Binding<EpisodeCard>>>,
    actions_row: RowId,
    tabs_row: RowId,
    seasons_row: RowId,
    up_next_row: RowId,
    episodes_row: RowId,
    pending_scroll: Cell<Option<f32>>,
    source_episode: RefCell<Option<EpisodeCard>>,
    source_owner: RefCell<Option<akaru_app::ProfileId>>,
    source_copies: RefCell<Vec<EpisodeCopy>>,
    source_task: RefCell<Option<tokio::task::AbortHandle>>,
    source_generation: Cell<u64>,
    alerts: alerts::AlertState,
    order: watch_order::State,
    streaming: streaming::State,
    downloads: Rc<LiveDownloads>,
}

impl TitleController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        view: TitleView,
        seasons: Vec<ServerSeason>,
        saved_season: Option<&TitleKey>,
    ) -> Rc<Self> {
        let key = view.card.key.clone();
        let ids = ui.global::<Ids>();
        let card = view.card.clone();

        ctx.shelf.replace(
            (card.kind != TitleKind::Manga)
                .then(|| Rc::new(Shelf::new(&view, &view.episodes, &seasons))),
        );

        let mut header = ctx.cards.header(&card, &view.overview);

        if ui.global::<crate::DiscordData>().get_enabled() {
            let media = match (&key, card.kind) {
                (TitleKey::AniList(id), TitleKind::Manga) => {
                    akaru_app::PresenceMedia::reading(id.get())
                }
                _ => ctx.app.title_presence(
                    &key,
                    (card.kind == TitleKind::Movie).then_some(&EpisodeRef::Movie),
                ),
            };

            ctx.bind_privacy(ui, media);
        }
        header.playable = !card.playable_sources.is_empty()
            || view
                .episodes
                .snapshot()
                .iter()
                .any(|ep| !ep.availability.is_empty());
        if card.kind == TitleKind::Manga {
            header.progress_text = SharedString::new();
            if card.episode_count > 0 {
                let unit = if card.episode_count == 1 {
                    "chapter"
                } else {
                    "chapters"
                };

                header.format_line =
                    format!("{} · {} {unit}", header.format_line, card.episode_count).into();
            }
        }

        if !seasons.is_empty() {
            header.seasons = ModelRc::new(VecModel::from(
                seasons
                    .iter()
                    .map(|season| SharedString::from(season.name.as_str()))
                    .collect::<Vec<_>>(),
            ));
        }

        if matches!(key, TitleKey::Server { .. }) || !seasons.is_empty() {
            header.in_library |= view
                .episodes
                .snapshot()
                .iter()
                .any(|episode| !episode.availability.is_empty())
                || seasons.iter().any(|season| {
                    season
                        .episodes
                        .snapshot()
                        .iter()
                        .any(|episode| !episode.availability.is_empty())
                });
            header.playable |= header.in_library;
        }

        let watches: Vec<_> = seasons
            .iter()
            .map(|season| season_watch(ctx, &card, season))
            .collect();
        let resumed = next_season(&watches).and_then(|index| seasons.get(index));
        let initial_season = season_index(
            seasons.iter().map(|season| (&season.key, season.number)),
            saved_season.or(resumed.map(|season| &season.key)),
        );
        let controller = Rc::new_cyclic(|me: &Weak<Self>| {
            let episodes = DiffModel::new();
            let weak = me.clone();

            episodes.observe(move |changes: &[RowChange]| {
                let structural = changes
                    .iter()
                    .any(|change| !matches!(change, RowChange::Changed { .. }));

                if structural && let Some(controller) = weak.upgrade() {
                    controller.episodes_changed();
                }
            });

            Self {
                ctx: ctx.clone(),
                me: me.clone(),
                focus: RefCell::new(PageFocus::with_chrome(
                    ui,
                    focus::section(ids.get_title()),
                    Exit::ToHistory,
                )),
                key: key.clone(),
                card: RefCell::new(card.clone()),
                base_header: RefCell::new(header.clone()),
                actions: RefCell::new(Vec::new()),
                action_items: Rc::new(VecModel::default()),
                up_next: Rc::new(VecModel::default()),
                characters: Rc::new(VecModel::default()),
                season_items: Rc::new(VecModel::default()),
                related: Rc::new(VecModel::default()),
                destinations: RefCell::default(),
                related_task: RefCell::default(),
                dates_task: RefCell::default(),
                dates: Rc::default(),
                presentation_task: RefCell::new(None),
                season_task: RefCell::new(None),
                trailer_task: RefCell::new(None),
                trailers: RefCell::new(Vec::new()),
                trailers_row: focus::row(ids.get_title_trailers_row()),
                tracked_episode_count: Cell::new(None),
                episodes,
                all_episodes: view.episodes,
                seasons: RefCell::new(seasons),
                season: Cell::new(0),
                binding: RefCell::new(None),
                actions_row: focus::row(ids.get_title_actions_row()),
                tabs_row: focus::row(ids.get_title_tabs_row()),
                seasons_row: focus::row(ids.get_title_seasons_row()),
                up_next_row: focus::row(ids.get_title_up_next_row()),
                episodes_row: focus::row(ids.get_title_episodes_row()),
                pending_scroll: Cell::new(None),
                source_episode: RefCell::new(None),
                source_owner: RefCell::new(None),
                source_copies: RefCell::new(Vec::new()),
                source_task: RefCell::new(None),
                source_generation: Cell::new(0),
                alerts: alerts::AlertState::default(),
                order: watch_order::State::default(),
                streaming: streaming::State::default(),
                downloads: {
                    let weak = me.clone();

                    LiveDownloads::watch(ctx, move |_, before, after| {
                        if let Some(this) = weak.upgrade() {
                            this.download_changed(before, after);
                        }
                    })
                },
            }
        });
        let data = ui.global::<TitleData>();

        ui.global::<ShownTitle>()
            .on_flowing(|text| crate::text::one_paragraph(&text).into());
        data.set_header(header);
        data.set_can_expand(false);
        data.set_expanded(false);
        data.set_current_key(-1);
        data.set_tab(-1);
        data.set_switching_season(false);
        data.set_previous_episodes(ModelRc::default());
        data.set_related(ModelRc::from(controller.related.clone()));
        data.set_finding_related(false);
        data.set_source_name(SharedString::new());
        data.set_revisit(false);
        data.set_trailers(ModelRc::default());
        data.set_actions(ModelRc::from(controller.action_items.clone()));
        data.set_characters(ModelRc::from(controller.characters.clone()));
        data.set_up_next(ModelRc::from(controller.up_next.clone()));
        data.set_episodes(ModelRc::from(controller.episodes.clone()));
        data.set_season(initial_season as i32);
        data.set_scroll(0.0);
        data.set_source_drawer(false);
        data.set_episode_info_open(false);
        controller.connect_streaming(ui);
        controller.connect_alerts(ui);
        controller.connect_order(ui);

        controller.bind_episodes(initial_season);
        controller.refresh_actions();
        controller.connect(ui);
        controller.load_presentation();
        controller.load_dates();
        controller.load_season_metadata();
        controller.load_trailers();

        let content = controller.focus.borrow().content();
        let header = data.get_header();
        let key = if header.kind != "Manga"
            && (header.playable || ui.global::<StreamingData>().get_available())
        {
            PLAY_KEY
        } else {
            LIST_KEY
        };

        controller.focus.borrow_mut().prefer(Target::item(
            content,
            controller.actions_row,
            focus::key(key as usize),
        ));
        controller.rebuild();

        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<TitleData>();
        let weak = Rc::downgrade(self);

        data.on_layout_changed(move || {
            if let Some(page) = weak.upgrade() {
                page.rebuild();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_tab(move |tab| {
            if let Some(page) = weak.upgrade() {
                page.select_tab(tab);
            }
        });

        let weak = Rc::downgrade(self);

        ui.global::<ShownTitle>().on_section_seen(move || {
            if let Some(page) = weak.upgrade()
                && let Some(ui) = page.ctx.ui.upgrade()
                && page.related_task.borrow().is_none()
            {
                page.find_related(&ui);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_related(move |index| {
            if let Some(page) = weak.upgrade() {
                page.open_related(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_sources_closed(move || {
            if let Some(page) = weak.upgrade() {
                page.clear_source_data();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_play(move || {
            if let Some(controller) = weak.upgrade() {
                controller.play(None);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_act(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.act(key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_play_episode(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.play(Some(key));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_play_from(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.open_sources((key >= 0).then_some(key));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_download_episode(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.download_episode(key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_mark_episode(move |key, watched| {
            if let Some(controller) = weak.upgrade() {
                controller.mark_episode(key, watched);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_download_season(move || {
            if let Some(controller) = weak.upgrade() {
                controller.download_season();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_choose_copy(move |index, pinned| {
            if let Some(controller) = weak.upgrade() {
                controller.choose_copy(index, pinned);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close_sources(move || {
            if let Some(controller) = weak.upgrade() {
                controller.close_sources();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select_season(move |index| {
            if let Some(controller) = weak.upgrade() {
                controller.select_season(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_play_trailer(move |index| {
            if let (Some(controller), Ok(index)) = (weak.upgrade(), usize::try_from(index)) {
                controller.play_trailer(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_trailer(move || {
            if let Some(controller) = weak.upgrade() {
                controller.open_trailer();
            }
        });
        data.on_scrolled(|_, _| {});
    }

    fn select_tab(&self, tab: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<TitleData>();

        if !data
            .get_enabled_tabs()
            .row_data(tab as usize)
            .unwrap_or(false)
        {
            return;
        }
        data.set_tab(tab);
        if tab == RELATED && self.related_task.borrow().is_none() {
            self.find_related(&ui);
        }
        self.rebuild();
    }

    fn find_related(&self, ui: &AppWindow) {
        let app = self.ctx.app.clone();
        let key = self.key.clone();
        let profile = app.active_profile().map(|p| p.id);
        let weak = self.me.clone();

        ui.global::<TitleData>().set_finding_related(true);

        let task = self
            .ctx
            .spawn(async move { app.watch_order(&key).await }, move |order| {
                let Some(page) = weak.upgrade() else { return };
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<TitleData>();

                if page.ctx.app.active_profile().map(|p| p.id) != profile
                    || data.get_header().id != page.ctx.cards.id(&page.key)
                {
                    return;
                }
                data.set_finding_related(false);

                let mut destinations = Vec::new();
                let mut related = Vec::new();

                for entry in order.into_iter().flat_map(|order| order.entries) {
                    if entry.current {
                        continue;
                    }

                    let target = entry
                        .library
                        .as_ref()
                        .and_then(|library| library.season.clone())
                        .filter(|_| matches!(entry.key, TitleKey::Server { .. }))
                        .unwrap_or_else(|| entry.key.clone());
                    let url =
                        page.ctx
                            .cards
                            .artwork
                            .key(&entry.key, entry.cover.as_deref(), Kind::Cover);
                    let detail = [entry.relation, entry.format, entry.release]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");

                    destinations.push(target);
                    related.push(TitlePersonRow {
                        name: entry.title.into(),
                        detail: detail.into(),
                        portrait: page.ctx.cards.artwork.image(&url, Kind::Cover),
                        portrait_url: url.into(),
                    });
                }
                *page.destinations.borrow_mut() = destinations;
                page.related.set_vec(related);
                page.rebuild();
            });

        *self.related_task.borrow_mut() = Some(task);
    }

    fn open_related(&self, index: i32) {
        let Some(key) = self.destinations.borrow().get(index as usize).cloned() else {
            return;
        };
        let season = self
            .seasons
            .borrow()
            .iter()
            .position(|season| season.key == key);

        if let Some(index) = season {
            self.select_season(index as i32);
        } else if key != self.key {
            self.ctx.open(Page::title(key));
        }
    }

    fn load_dates(&self) {
        let TitleKey::AniList(id) = self.key else {
            return;
        };

        if self.card.borrow().kind != TitleKind::Anime || self.seasons.borrow().len() > 1 {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        let task = self.ctx.spawn(
            async move {
                let cached = app
                    .hydrate_anime(&AnimeQuery::new(id), LoadPolicy::Offline)
                    .await
                    .ok()?;
                let dates: HashMap<u32, String> = cached
                    .cached
                    .metadata
                    .episodes
                    .into_iter()
                    .filter_map(|(code, episode)| {
                        let date = episode.air_date?.parse::<jiff::civil::Date>().ok()?;
                        Some((code.parse().ok()?, date.strftime("%b %-d, %Y").to_string()))
                    })
                    .collect();

                Some(dates)
            },
            move |dates| {
                let (Some(page), Some(dates)) = (weak.upgrade(), dates) else {
                    return;
                };

                page.episodes.patch(|row| set_date(row, &dates));
                *page.dates.borrow_mut() = dates;
            },
        );

        *self.dates_task.borrow_mut() = Some(task);
    }

    fn load_presentation(self: &Rc<Self>) {
        if self.ctx.is_offline() || self.card.borrow().kind == TitleKind::Manga {
            return;
        }

        let app = self.ctx.app.clone();
        let key = self.key.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move { app.title_presentation(&key).await },
            move |presentation| {
                let (Some(controller), Some(presentation)) = (weak.upgrade(), presentation) else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<TitleData>();

                if data.get_header().id != controller.ctx.cards.id(&controller.key) {
                    return;
                }

                {
                    let mut header = controller.base_header.borrow_mut();

                    if matches!(controller.key, TitleKey::AniList(_))
                        && !controller.ctx.cards.has_override(&controller.key)
                        && let Some(title) = presentation.title.as_deref()
                    {
                        header.title = title.into();
                    }
                    if let Some(alternate) = presentation.alternate_title.as_deref()
                        && !header.title.as_str().eq_ignore_ascii_case(alternate)
                    {
                        header.alt_title = alternate.into();
                    } else if header.alt_title == header.title {
                        header.alt_title = SharedString::new();
                    }
                    if let Some(release) = presentation.release {
                        header.format_line = format!("{release} · {}", header.kind).into();
                    }
                    header.studio = presentation.studio.unwrap_or_default().into();
                    header.status = presentation.list_status.unwrap_or_default().into();
                    if matches!(header.status.as_str(), "Watching" | "Rewatching")
                        && controller.seasons.borrow().len() <= 1
                    {
                        controller
                            .tracked_episode_count
                            .set(presentation.tracked_progress);
                    }
                    if let Some(progress) = presentation.tracked_progress
                        && !header.total_text.is_empty()
                    {
                        header.progress_text = progress.to_string().into();
                    }
                    header.rankings = ModelRc::new(VecModel::from(
                        presentation
                            .rankings
                            .into_iter()
                            .map(SharedString::from)
                            .collect::<Vec<_>>(),
                    ));
                    header.trailer_url = presentation.trailer_url.unwrap_or_default().into();
                }
                controller.apply_season_header(&ui);

                controller.characters.set_vec(
                    presentation
                        .characters
                        .into_iter()
                        .map(|member| {
                            let url = member
                                .portrait
                                .filter(|url| url.starts_with("https://"))
                                .unwrap_or_default();
                            TitlePersonRow {
                                name: member.name.into(),
                                detail: member.detail.into(),
                                portrait: controller.ctx.cards.artwork.image(&url, Kind::Cover),
                                portrait_url: url.into(),
                            }
                        })
                        .collect::<Vec<_>>(),
                );
                controller.fill_up_next(&controller.episode_cards());
                controller.rebuild();
            },
        );

        *self.presentation_task.borrow_mut() = Some(task);
    }

    fn load_season_metadata(self: &Rc<Self>) {
        if self.card.borrow().kind == TitleKind::Manga {
            return;
        }

        let seasons = self.seasons.borrow().clone();

        if seasons.len() <= 1 {
            return;
        }

        let app = self.ctx.app.clone();
        let key = self.key.clone();
        let offline = self.ctx.is_offline();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move { app.enrich_seasons(&key, seasons, offline).await },
            move |enriched| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };

                if ui.global::<TitleData>().get_header().id
                    != controller.ctx.cards.id(&controller.key)
                {
                    return;
                }

                *controller.seasons.borrow_mut() = enriched;
                controller.apply_season_header(&ui);
                controller.rebuild();
            },
        );

        *self.season_task.borrow_mut() = Some(task);
    }

    fn apply_season_header(&self, ui: &AppWindow) {
        let base = self.base_header.borrow().clone();
        let card = self.card.borrow().clone();
        let seasons = self.seasons.borrow();
        let mut header = base.clone();

        if !seasons.is_empty() {
            header.seasons = ModelRc::new(VecModel::from(
                seasons
                    .iter()
                    .map(|season| SharedString::from(season.name.as_str()))
                    .collect::<Vec<_>>(),
            ));
        }

        let multi_season =
            !matches!(card.kind, TitleKind::Movie | TitleKind::Manga) && seasons.len() > 1;

        if multi_season {
            let pills = seasons
                .iter()
                .map(|season| build_season_pill(&self.ctx, season, &base))
                .collect::<Vec<_>>();

            self.season_items.set_vec(pills);
            header.season_items = ModelRc::from(self.season_items.clone());
        } else {
            self.season_items.set_vec(Vec::new());
            header.season_items = ModelRc::default();
        }

        let active_index = self.season.get();

        if multi_season
            && let Some(season) = seasons.get(active_index)
            && season_overrides_header(season, &base)
        {
            let (_, is_specials) = season_kind_flags(season);
            let episodes = season.episodes.snapshot();

            if let Some(poster) = season.metadata.poster.as_deref() {
                let url = season_artwork_url(&self.ctx, season, poster, Kind::Cover);

                if !url.is_empty() {
                    header.cover = self.ctx.cards.artwork.image(&url, Kind::Cover);
                    header.cover_url = url.into();
                }
            }

            if let Some(backdrop) = season.metadata.backdrop.as_deref() {
                let url = season_artwork_url(&self.ctx, season, backdrop, Kind::Banner);

                if !url.is_empty() {
                    header.banner = self.ctx.cards.artwork.image(&url, Kind::Banner);
                    header.banner_url = url.into();
                }
            }

            if let Some(subtitle) = season_subtitle(season, &base) {
                header.season_title = subtitle.into();
            }

            if let Some(release) = season_release_text(&season.metadata) {
                header.format_line = format!("{release} · {}", header.kind).into();
            }

            let total = season
                .metadata
                .episode_count
                .or_else(|| u32::try_from(episodes.len()).ok().filter(|&n| n > 0));

            if let Some(total) = total {
                let watched = episodes
                    .iter()
                    .filter(|episode| watched_episode(&self.ctx.app, &card, episode))
                    .count();

                header.total_text = total.to_string().into();
                header.progress_text = watched.to_string().into();
            }

            if let Some(overview) = season
                .metadata
                .overview
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty() && *text != base.synopsis.as_str().trim())
            {
                let cards: Vec<_> = episodes.iter().cloned().collect();

                header.season_synopsis = crate::text::strip_markup(overview).into();
                header.season_unseen =
                    season_unseen_for_spoilers(&self.ctx.app, &card, season, &cards)
                        && !is_specials;
            }

            header.season_identity = format!("season:{active_index}").into();
        }

        ui.global::<TitleData>().set_header(header);
        self.update_primary(ui);
    }

    fn load_trailers(self: &Rc<Self>) {
        let card = self.card.borrow();

        if self.ctx.is_offline()
            || card.kind == TitleKind::Manga
            || (!matches!(card.key, TitleKey::Server { .. })
                && !card
                    .playable_sources
                    .iter()
                    .any(|source| matches!(source, Availability::ServerItem { .. })))
        {
            return;
        }

        let app = self.ctx.app.clone();
        let card = card.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move { app.title_trailers(&card).await },
            move |result| {
                let (Some(controller), Ok(clips)) = (weak.upgrade(), result) else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<TitleData>();

                if clips.is_empty()
                    || data.get_header().id != controller.ctx.cards.id(&controller.key)
                    || controller.trailer_task.borrow_mut().take().is_none()
                {
                    return;
                }

                let labels = clips
                    .iter()
                    .map(|clip| {
                        let name = clip.title.split_whitespace().collect::<Vec<_>>().join(" ");
                        let name = if name.is_empty() { "Trailer" } else { &name };
                        match clip.duration.map(|time| time.as_secs()) {
                            Some(seconds) if seconds > 0 => {
                                format!("{name} · {}:{:02}", seconds / 60, seconds % 60).into()
                            }
                            _ => SharedString::from(name),
                        }
                    })
                    .collect::<Vec<_>>();

                *controller.trailers.borrow_mut() = clips;
                data.set_trailers(ModelRc::new(VecModel::from(labels)));
                controller.rebuild();
            },
        );

        *self.trailer_task.borrow_mut() = Some(task);
    }

    fn play_trailer(&self, index: usize) {
        let clip = self.trailers.borrow().get(index).cloned();
        if let Some(clip) = clip {
            self.ctx
                .open(Page::Player(PlayRequest::Trailer(Box::new(clip))));
        }
    }

    fn open_trailer(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let url = ui
            .global::<TitleData>()
            .get_header()
            .trailer_url
            .to_string();

        if url.is_empty() {
            return;
        }

        let weak = self.me.clone();

        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || crate::browser::open(&url)).await },
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    match result {
                        Ok(Ok(opened)) => {
                            if let Some(notice) = opened.notice("trailer link") {
                                controller.ctx.toast(&notice);
                            }
                        }
                        _ => controller
                            .ctx
                            .toast("Couldn’t open the trailer. Try again."),
                    }
                }
            },
        );
    }

    fn fill_up_next(&self, episodes: &[EpisodeCard]) {
        let card = self.card.borrow();

        if card.kind == TitleKind::Movie {
            self.up_next.set_vec(Vec::new());
            return;
        }

        let catalog_streams = matches!(card.key, TitleKey::AniList(_))
            && self
                .ctx
                .ui
                .upgrade()
                .is_some_and(|ui| ui.global::<StreamingData>().get_available());
        let playable = || {
            episodes.iter().filter(|episode| {
                matches!(episode.reference, EpisodeRef::Main { .. })
                    && (!episode.availability.is_empty() || catalog_streams)
            })
        };
        let tracked = self.tracked_episode_count.get();
        let unwatched = |episode: &&EpisodeCard| {
            if let (Some(count), EpisodeRef::Main { number }) = (tracked, &episode.reference) {
                *number > count
            } else {
                !watched_episode(&self.ctx.app, &card, episode)
            }
        };

        let revisit = !playable().any(|episode| unwatched(&episode));
        let next: Vec<Episode> = playable()
            .filter(|episode| revisit || unwatched(episode))
            .take(UP_NEXT)
            .map(|episode| {
                let mut row = self.ctx.cards.aired(episode, &card.title);

                row.unseen = !revisit;

                row.key = episode_key(&self.ctx.cards, episode);
                if let Some(season) = self.seasons.borrow().get(self.season.get()) {
                    row.season = season
                        .number
                        .and_then(|number| number.try_into().ok())
                        .unwrap_or_default();
                    row.total = episodes.len().to_string().into();
                } else if card.episode_count > 0 {
                    row.total = card.episode_count.to_string().into();
                }
                row
            })
            .collect();

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<TitleData>()
                .set_revisit(revisit && !next.is_empty());
        }

        self.up_next.set_vec(next);
    }

    fn refresh_actions(&self) {
        let actions = self.ctx.app.actions(&self.key).unwrap_or_default();
        let mut items: Vec<ActionItem> = actions
            .iter()
            .filter(|item| {
                !matches!(item.action, MediaAction::Request { .. }) || item.availability.is_ok()
            })
            .filter_map(|item| {
                let key = action_key(&item.action)?;

                Some(ActionItem {
                    key,
                    label: action_label(&item.action).into(),
                    enabled: item.availability.is_ok(),
                    reason: item
                        .availability
                        .err()
                        .map(|reason| crate::text::sentence(&reason.to_string()))
                        .unwrap_or_default()
                        .into(),
                })
            })
            .collect();

        if matches!(self.key, TitleKey::AniList(_)) {
            items.insert(
                0,
                ActionItem {
                    key: AUTO_DOWNLOADER_KEY,
                    label: "Auto downloader rule".into(),
                    enabled: true,
                    reason: "".into(),
                },
            );
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<TitleData>().set_can_download(
                items
                    .iter()
                    .any(|action| action.key == DOWNLOAD_KEY && action.enabled),
            );
        }
        *self.actions.borrow_mut() = actions;
        self.action_items.set_vec(items);
        self.rebuild();
    }

    fn request(&self, key: &TitleKey) {
        if let (Some(ui), Some((kind, id))) =
            (self.ctx.ui.upgrade(), self.ctx.app.seerr_target(key))
        {
            crate::pages::seerr::open_request(&ui, kind, id);
        }
    }

    fn act(self: &Rc<Self>, key: i32) {
        if key == WATCH_ORDER_KEY {
            self.launch_order();
            return;
        }
        if key == AUTO_DOWNLOADER_KEY && matches!(self.key, TitleKey::AniList(_)) {
            let card = self.card.borrow();

            self.ctx.open(Page::AutoDownloadRule(
                self.key.clone(),
                card.title.clone(),
                card.artwork.poster.clone(),
            ));

            return;
        }

        let action = self
            .actions
            .borrow()
            .iter()
            .find(|item| action_key(&item.action) == Some(key))
            .cloned();
        let Some(item) = action else {
            return;
        };

        if let Err(reason) = item.availability {
            self.ctx.toast(&crate::text::explain(&reason));
            return;
        }

        if let MediaAction::Request { key } = &item.action {
            self.request(key);
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let action = item.action;

        self.ctx
            .spawn(async move { app.perform(action).await }, move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(ActionOutcome::WatchStateChanged { watched, .. }) => {
                        controller.watched(watched)
                    }
                    Ok(ActionOutcome::DownloadQueued { added, .. }) => {
                        controller.ctx.toast(&added_to_downloads(added as usize));
                    }
                    Ok(ActionOutcome::Navigate { route }) => match Page::from_route(route) {
                        Ok(page) => controller.ctx.open(page),
                        Err(reason) => controller.ctx.toast(&crate::text::explain(&reason)),
                    },
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
                }
            });
    }

    fn watched(&self, watched: bool) {
        self.card.borrow_mut().watched = watched;

        let card = self.card.borrow().clone();

        self.episodes.patch(|row| {
            let next = is_watched(
                &card,
                &EpisodeRef::Main {
                    number: u32::try_from(row.number).unwrap_or_default(),
                },
            ) || (watched && card.kind == TitleKind::Movie);
            let changed = row.watched != next;

            row.watched = next;
            changed
        });

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.base_header.borrow_mut().watched = watched;
            self.apply_season_header(&ui);
        }

        self.fill_up_next(&self.episode_cards());
        self.refresh_actions();
        self.ctx.toast(marked(watched));
    }

    fn mark_episode(self: &Rc<Self>, key: i32, watched: bool) {
        let Some(item) = self.ctx.cards.key(key) else {
            return;
        };
        let action = if watched {
            MediaAction::MarkWatched { key: item }
        } else {
            MediaAction::MarkUnwatched { key: item }
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx
            .spawn(async move { app.perform(action).await }, move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(_) => controller.episode_marked(key, watched),
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
                }
            });
    }

    fn episode_marked(&self, key: i32, watched: bool) {
        if !watched {
            self.card.borrow_mut().watched = false;
            self.base_header.borrow_mut().watched = false;
        }

        self.episodes.patch(|row| {
            let changed = row.key == key && row.watched != watched;

            if changed {
                row.watched = watched;
            }
            changed
        });

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.apply_season_header(&ui);
        }
        self.fill_up_next(&self.episode_cards());
        self.ctx.toast(marked(watched));
    }

    fn episode_view(&self) -> View<EpisodeCard> {
        self.seasons.borrow().get(self.season.get()).map_or_else(
            || self.all_episodes.clone(),
            |season| season.episodes.clone(),
        )
    }

    fn episode_cards(&self) -> Vec<EpisodeCard> {
        self.episode_view().snapshot().iter().cloned().collect()
    }

    fn select_season(&self, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<TitleData>();

        if index < 0 || index as usize >= self.seasons.borrow().len() {
            return;
        }
        data.set_tab(EPISODES);
        data.set_season(index);
        if self.season.get() != index as usize {
            self.bind_episodes(index as usize);
        } else {
            self.rebuild();
        }
    }

    fn bind_episodes(&self, index: usize) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<TitleData>();

            data.set_revealed_episode(-1);
            if self.season.get() != index
                && !self.episodes.is_empty()
                && ui.global::<Motion>().get_on()
            {
                let old = self
                    .episodes
                    .rows()
                    .iter()
                    .take(24)
                    .cloned()
                    .collect::<Vec<_>>();

                data.set_switching_season(true);
                data.set_previous_episodes(ModelRc::new(VecModel::from(old)));
            }
        }
        self.season.set(index);

        let cards = self.ctx.cards.clone();
        let card = self.card.borrow().clone();
        let app = self.ctx.app.clone();
        let downloads = self.downloads.clone();
        let view = self.episode_view();
        let dates = self.dates.clone();

        self.binding.borrow_mut().take();
        *self.binding.borrow_mut() = bind(&self.episodes, &view, move |episode| {
            let watched = watched_episode(&app, &card, &episode);
            let mut row = cards.episode_row(&episode, watched);

            row.key = episode_key(&cards, &episode);
            if let Some(progress) = card
                .progress
                .as_ref()
                .filter(|p| p.episode == episode.reference)
            {
                row.progress = fraction(progress.position, progress.duration);
            }
            set_date(&mut row, &dates.borrow());

            set_copies(&mut row, &app, &episode);
            row.transfer = downloads.episode(&card.key, &episode);

            if !matches!(
                episode.reference,
                EpisodeRef::Main { .. } | EpisodeRef::Movie
            ) {
                row.title = episode.title.as_str().into();
            }

            row
        })
        .ok();

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.apply_season_header(&ui);
        }
        self.fill_up_next(&self.episode_cards());
        if self.binding.borrow().is_none()
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            ui.global::<TitleData>().set_switching_season(false);
        }
        self.rebuild();
    }

    fn download_changed(&self, before: &Transfer, after: &Transfer) {
        let episodes = self.episode_view().snapshot();

        for (index, episode) in episodes.iter().enumerate() {
            if !before.matches(&self.key, episode) && !after.matches(&self.key, episode) {
                continue;
            }

            let transfer = self.downloads.episode(&self.key, episode);
            let key = episode_key(&self.ctx.cards, episode);

            self.episodes.patch_rows([index], |row| {
                if row.key != key || row.transfer == transfer {
                    return false;
                }

                if (row.transfer.phase == DownloadPhase::Done)
                    != (transfer.phase == DownloadPhase::Done)
                {
                    set_copies(row, &self.ctx.app, episode);
                }
                row.transfer = transfer.clone();
                true
            });
        }

        self.refresh_release_downloads(before, after);
    }

    fn set_episode_pending(&self, key: i32, phase: DownloadPhase) {
        self.episodes.patch(|row| {
            if row.key != key || !row.transfer.key.is_empty() {
                return false;
            }
            row.transfer.phase = phase;
            true
        });
    }

    fn handle_download(&self, ui: &AppWindow, row: &EpisodeRow) {
        let actions = ui.global::<crate::DownloadActions>();

        match row.transfer.phase {
            DownloadPhase::Queued | DownloadPhase::Running => actions.invoke_queue(),
            DownloadPhase::Failed | DownloadPhase::Paused => {
                actions.invoke_resume(row.transfer.key.clone())
            }
            DownloadPhase::Done => (),
            _ if row.playable => ui.global::<TitleData>().invoke_download_episode(row.key),
            _ => (),
        }
    }

    fn download_episode(self: &Rc<Self>, chosen: i32) {
        let Some(episode) = self.selected_episode(Some(chosen)) else {
            return;
        };

        self.set_episode_pending(chosen, DownloadPhase::Queued);

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.download_episode(&episode).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(outcome) => controller.ctx.toast(&queued(&[outcome])),
                    Err(error) => {
                        controller.set_episode_pending(chosen, DownloadPhase::Rejected);
                        controller.ctx.toast(&crate::text::explain(&error));
                    }
                }
            },
        );
    }

    fn download_season(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let key = self.key.clone();
        let season = self.seasons.borrow().get(self.season.get()).cloned();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                match season {
                    Some(season) => app.download_season(&season).await,
                    None => app.download_title(key).await,
                }
            },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(outcomes) => controller.ctx.toast(&queued(&outcomes)),
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
                }
            },
        );
    }

    fn selected_episode(&self, chosen: Option<i32>) -> Option<EpisodeCard> {
        let card = self.card.borrow();
        let episodes = self.episode_view().snapshot();
        let unseen = |ep: &EpisodeCard| match (self.tracked_episode_count.get(), &ep.reference) {
            (Some(count), EpisodeRef::Main { number }) => !card.watched && *number > count,
            _ => !watched_episode(&self.ctx.app, &card, ep),
        };

        let selected = match chosen {
            Some(key) => episodes
                .iter()
                .find(|episode| episode_key(&self.ctx.cards, episode) == key),
            None => {
                let playable = || {
                    episodes
                        .iter()
                        .filter(|episode| !episode.availability.is_empty())
                };

                card.progress
                    .as_ref()
                    .and_then(|progress| {
                        playable().find(|episode| {
                            episode.reference == progress.episode && unseen(episode)
                        })
                    })
                    .or_else(|| playable().find(|episode| unseen(episode)))
                    .or_else(|| playable().next())
                    .or_else(|| {
                        matches!(card.key, TitleKey::AniList(_))
                            .then(|| {
                                episodes
                                    .iter()
                                    .find(|episode| unseen(episode))
                                    .or_else(|| episodes.front())
                            })
                            .flatten()
                    })
            }
        };

        selected.cloned().or_else(|| {
            (chosen.is_none()
                && card.kind == TitleKind::Movie
                && (!card.playable_sources.is_empty() || matches!(card.key, TitleKey::AniList(_))))
            .then(|| EpisodeCard {
                title_key: card.key.clone(),
                reference: EpisodeRef::Movie,
                season: None,
                title: card.title.clone(),
                overview: String::new(),
                thumbnail: card.artwork.backdrop.clone(),
                duration: None,
                availability: card.playable_sources.clone(),
            })
        })
    }

    fn play(&self, chosen: Option<i32>) {
        let Some(episode) = self.selected_episode(chosen) else {
            self.ctx
                .toast("There is nothing to play for this title yet.");
            return;
        };

        if self.ctx.sample.get()
            && !episode.availability.iter().any(|source| matches!(source, Availability::LocalFile(id) if !id.as_str().starts_with("synthetic-title-")))
        {
            let card = self.card.borrow();

            self.ctx.open(Page::Player(PlayRequest::Title {
                key: card.key.clone(),
                series: Some(card.title.clone()),
                episode: Some(episode_label(&episode.reference)),
            }));
            return;
        }

        let streaming = matches!(episode.title_key, TitleKey::AniList(_))
            && matches!(
                episode.reference,
                EpisodeRef::Main { .. } | EpisodeRef::Movie
            )
            && !self.ctx.is_offline();
        let prefer_streaming = streaming
            && ((!self.ctx.app.is_offline_mode() && self.has_stream_preference(&episode))
                || self.ctx.app.episode_copies(&episode).is_empty());

        if prefer_streaming && let Some(page) = self.me.upgrade() {
            page.present_sources(episode, None);

            return;
        }

        self.play_copy(episode, None);
    }

    fn play_copy(&self, episode: EpisodeCard, chosen: Option<Availability>) {
        self.ctx.open(Page::Player(PlayRequest::Catalog {
            episode: Box::new(episode),
            chosen,
            series: self.card.borrow().title.clone(),
        }));
    }

    fn open_sources(self: &Rc<Self>, chosen: Option<i32>) {
        let Some(episode) = self.selected_episode(chosen).filter(|episode| {
            !episode.availability.is_empty() || matches!(episode.title_key, TitleKey::AniList(_))
        }) else {
            self.ctx.toast("This title has no episodes to play yet.");
            return;
        };

        self.present_sources(episode, None);
    }

    fn present_sources(
        self: &Rc<Self>,
        episode: EpisodeCard,
        requested: Option<akaru_app::streaming::StreamingSource>,
    ) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if ui.get_route_loading() {
            return;
        }
        self.close_sources();
        self.cancel_stream_warm();
        *self.source_owner.borrow_mut() = self.ctx.app.active_profile().map(|profile| profile.id);
        self.replace_source_episode(episode);
        self.open_stream_options(requested);
        ui.global::<TitleData>().set_source_drawer(true);
    }

    fn current_source(&self) -> bool {
        self.source_episode.borrow().is_some()
            && self.source_owner.borrow().is_some()
            && self.ctx.app.active_profile().map(|profile| profile.id)
                == *self.source_owner.borrow()
    }

    fn replace_source_episode(self: &Rc<Self>, episode: EpisodeCard) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<TitleData>();

        self.source_generation
            .set(self.source_generation.get().wrapping_add(1));
        if let Some(task) = self.source_task.borrow_mut().take() {
            task.abort();
        }

        let unseen = !matches!(episode.reference, EpisodeRef::Movie)
            && !watched_episode(&self.ctx.app, &self.card.borrow(), &episode)
            && data.get_revealed_episode() != episode_key(&self.ctx.cards, &episode);
        let label = episode_label(&episode.reference);

        data.set_source_index(0);
        data.set_source_unseen(unseen);
        data.set_source_label(label.as_str().into());
        data.set_source_episode(
            if unseen && ui.global::<crate::SettingsData>().get_hide_spoiler_titles() {
                label.into()
            } else {
                episode.title.as_str().into()
            },
        );
        self.source_copies.borrow_mut().clear();
        self.show_copies(&self.ctx.app.episode_copies(&episode));
        *self.source_episode.borrow_mut() = Some(episode.clone());
        self.refresh_stream_context(&ui, &episode);

        if !episode
            .availability
            .iter()
            .any(|copy| matches!(copy, Availability::ServerItem { .. }))
        {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let generation = self.source_generation.get();
        let owner = self.source_owner.borrow().clone();

        let task = self.ctx.spawn(
            async move {
                if app.active_profile().map(|profile| profile.id) != owner {
                    return Vec::new();
                }
                app.episode_versions(&episode).await
            },
            move |copies| {
                if let Some(controller) = weak.upgrade()
                    && controller.source_generation.get() == generation
                    && controller.current_source()
                {
                    controller.show_copies(&copies);
                }
            },
        );

        *self.source_task.borrow_mut() = Some(task);
    }

    fn show_copies(&self, copies: &[EpisodeCopy]) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let rows: Vec<_> = copies
            .iter()
            .map(|copy| EpisodeSourceRow {
                name: copy.name.as_str().into(),
                quality: copy.quality.as_str().into(),
                place: place_label(copy.location).into(),
                local: copy.location == CopyLocation::Local,
            })
            .collect();

        let data = ui.global::<TitleData>();
        let previous = self
            .source_copies
            .borrow()
            .get(data.get_source_index() as usize)
            .map(|copy| copy.availability.clone());
        let index = previous
            .and_then(|selected| {
                copies
                    .iter()
                    .position(|copy| match (&selected, &copy.availability) {
                        (
                            Availability::ServerItem {
                                server,
                                item,
                                version: None,
                            },
                            Availability::ServerItem {
                                server: s, item: i, ..
                            },
                        ) => s == server && i == item,
                        _ => selected == copy.availability,
                    })
            })
            .unwrap_or(0);

        data.set_source_index(index as i32);
        *self.source_copies.borrow_mut() = copies.to_vec();
        ui.global::<TitleData>()
            .set_source_rows(ModelRc::new(VecModel::from(rows)));
    }

    fn close_sources(&self) {
        self.source_generation
            .set(self.source_generation.get().wrapping_add(1));
        self.cancel_stream_task();
        if let Some(task) = self.source_task.borrow_mut().take() {
            task.abort();
        }
        self.source_episode.borrow_mut().take();
        self.source_owner.borrow_mut().take();
        self.source_copies.borrow_mut().clear();
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<TitleData>();
            let animate = data.get_source_drawer() && ui.global::<Motion>().get_on();

            if data.get_source_drawer() && ui.global::<FieldFocus>().get_editing() {
                ui.invoke_reclaim_keys();
            }
            data.set_source_drawer(false);
            if !animate {
                self.clear_source_data();
            }
        }
    }

    fn clear_source_data(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<TitleData>();

        if data.get_source_drawer() {
            return;
        }
        self.close_stream_options();
        data.set_source_unseen(false);
        data.set_source_episode("".into());
        data.set_source_label("".into());
        data.set_source_rows(ModelRc::default());
    }

    fn choose_copy(self: &Rc<Self>, index: i32, pinned: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if !ui.global::<TitleData>().get_source_drawer()
            || data.get_tab() != 0
            || data.get_busy()
            || ui.get_route_loading()
            || !self.current_source()
        {
            return;
        }

        let copy = self
            .source_copies
            .borrow()
            .get(index as usize)
            .map(|copy| copy.availability.clone());
        let Some(copy) = copy else { return };
        let Some(episode) = self.source_episode.borrow().clone() else {
            return;
        };

        if !pinned {
            self.play_copy(episode, Some(copy));
            return;
        }

        let pin = match &copy {
            Availability::LocalFile(_) => SourcePin::Local,
            Availability::ServerItem { server, .. } => SourcePin::Server(server.clone()),
            _ => return,
        };
        let app = self.ctx.app.clone();
        let title = self.key.clone();
        let owner = self.source_owner.borrow().clone();

        data.set_busy(true);

        self.run_source_task(
            async move {
                app.pin_catalog_source(title.clone(), Some(pin))
                    .await
                    .map_err(akaru_app::CatalogError::from)?;

                if app.active_profile().map(|profile| profile.id) != owner {
                    return Err(akaru_app::streaming::StreamingError::ProfileChanged);
                }
                if let TitleKey::AniList(id) = title {
                    app.update_title_streaming(id, |settings| settings.source = None)
                        .await?;
                }

                Ok::<_, akaru_app::streaming::StreamingError>(())
            },
            move |controller, result| {
                if let Some(ui) = controller.ctx.ui.upgrade() {
                    ui.global::<StreamingData>().set_busy(false);
                }
                match result {
                    Ok(()) => controller.play_copy(episode, Some(copy)),
                    Err(error) => controller.ctx.toast(streaming::stream_message(&error)),
                }
            },
        );
    }

    fn episodes_changed(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<TitleData>();

            data.set_switching_season(false);
            self.update_primary(&ui);
        }
        self.rebuild();
    }

    fn update_primary(&self, ui: &AppWindow) {
        let data = ui.global::<TitleData>();
        let mut header = data.get_header();
        let card = self.card.borrow();

        if card.kind == TitleKind::Manga {
            return;
        }

        let movie = card.kind == TitleKind::Movie;
        let rows = self.episodes.rows();
        let seasons = self.seasons.borrow();
        let season = seasons.get(self.season.get());

        let total = if seasons.len() > 1 {
            season
                .and_then(|season| season.metadata.episode_count)
                .unwrap_or(rows.len() as u32)
        } else {
            card.episode_count.max(rows.len() as u32)
        };
        let observed = rows.iter().filter(|row| row.watched).count() as u32;

        let seen = if card.watched {
            total
        } else {
            self.tracked_episode_count
                .get()
                .unwrap_or(observed)
                .min(total)
        };

        if !movie && total > 0 {
            header.progress_text = seen.to_string().into();
            header.total_text = total.to_string().into();
        }

        let Some(episode) = self.selected_episode(None) else {
            data.set_current_key(-1);
            ui.global::<ShownTitle>().set_current_index(0);
            data.set_source_name(SharedString::new());
            data.set_header(header);
            return;
        };
        let key = episode_key(&self.ctx.cards, &episode);
        let place = rows.iter().position(|row| row.key == key);
        let row = place.map(|place| &rows[place]);
        let resume = card
            .progress
            .as_ref()
            .is_some_and(|p| p.episode == episode.reference)
            || (!movie && seen > 0);
        let watched = card.watched
            || row.is_some_and(|row| row.watched)
            || (!movie && total > 0 && seen >= total);
        let number = season
            .and_then(|s| s.number)
            .or_else(|| seasons.is_empty().then_some(1));

        header.play_label =
            primary_label(movie, number, &episode.reference, resume, watched).into();
        data.set_current_key(key);
        ui.global::<ShownTitle>()
            .set_current_index(place.unwrap_or_default() as i32);
        data.set_header(header);

        let preferred = if let TitleKey::AniList(id) = self.key
            && !self.ctx.app.is_offline_mode()
        {
            self.ctx.app.title_streaming_settings(id).source
        } else {
            None
        };
        let source = match preferred {
            Some(StreamingSource::Online) => "Online".to_owned(),
            Some(StreamingSource::Torrent) => "Torrent".to_owned(),
            Some(StreamingSource::Debrid) => "Debrid".to_owned(),
            None => row
                .and_then(|row| row.sources.row_data(0))
                .map(|name| display_source(name.as_str()))
                .unwrap_or_default(),
        };

        data.set_source_name(source.into());
    }

    fn rebuild(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let shell = ui.global::<crate::ShellLayout>();

        let width = logical_width(&ui) - shell.get_left() - shell.get_right();
        let forms = ui.global::<TitleForms>();
        let view = ui.global::<ShownTitle>();
        let data = ui.global::<TitleData>();
        let header = data.get_header();

        let columns = usize::try_from(forms.get_columns())
            .ok()
            .and_then(NonZeroUsize::new)
            .or(NonZeroUsize::new(episode_columns(width)))
            .unwrap_or(NonZeroUsize::MIN);
        let episode_flow = if forms.get_across() {
            Flow::Horizontal
        } else {
            Flow::Grid { columns }
        };

        let seasons = if data.get_series() {
            selectable_seasons(header.seasons.row_count())
        } else {
            0
        };
        let sources = header.kind != "Manga"
            && (header.playable || ui.global::<StreamingData>().get_available());
        let download =
            data.get_can_download()
                || (data.get_film()
                    && self.episodes.rows().first().is_some_and(|row| {
                        row.playable || row.transfer.phase != DownloadPhase::Idle
                    }));

        let actions = focus::keyed(toolbar_keys(
            sources,
            download,
            ui.global::<crate::DiscordData>().get_enabled(),
            data.get_can_expand(),
        ));
        let tab = view.get_section();
        let apart = forms.get_apart();
        let tabs = focus::keyed(
            data.get_enabled_tabs()
                .iter()
                .enumerate()
                .filter(|(index, enabled)| *enabled && !(apart && *index as i32 == EPISODES))
                .map(|(index, _)| index as i32)
                .chain((sources && seasons == 0).then_some(SOURCE_BUTTON))
                .collect::<Vec<_>>(),
        );
        let cast = match tab {
            RELATED => {
                self.related.row_count()
                    + usize::from(ui.global::<crate::WatchOrderData>().get_enabled())
            }
            CHARACTERS => self.characters.row_count(),
            _ => 0,
        };
        let cast_columns = ((width - 2. * (width * 0.032).clamp(18., 68.).round() + 16.) / 248.)
            .clamp(1., 5.) as usize;

        let mut rows = [
            Row::new(self.actions_row, Flow::Horizontal, actions),
            Row::new(
                self.seasons_row,
                Flow::Horizontal,
                focus::indexed(if seasons > 0 {
                    seasons + usize::from(sources)
                } else {
                    0
                }),
            ),
            Row::new(self.tabs_row, Flow::Horizontal, tabs),
            Row::new(
                self.trailers_row,
                Flow::Vertical,
                focus::indexed(if tab == TRAILERS {
                    self.trailers.borrow().len() + usize::from(!header.trailer_url.is_empty())
                } else {
                    0
                }),
            ),
            Row::new(
                self.up_next_row,
                Flow::Grid {
                    columns: NonZeroUsize::new(cast_columns).unwrap_or(NonZeroUsize::MIN),
                },
                focus::indexed(cast),
            ),
            Row::new(
                self.episodes_row,
                episode_flow,
                focus::indexed(if view.get_episodes_listed() {
                    self.episodes.len()
                } else {
                    0
                }),
            ),
        ];

        order_rows(&mut rows, &forms.get_order().iter().collect::<Vec<_>>());

        let mut focus = self.focus.borrow_mut();

        if focus.set_rows(rows) {
            focus.sync(&ui);
        }

        drop(focus);

        if !self.episodes.is_empty()
            && let Some(scroll) = self.pending_scroll.take()
        {
            ui.global::<TitleData>().set_scroll(scroll);
        }
    }
}

impl Controller for TitleController {
    fn current_season(&self) -> Option<TitleKey> {
        self.seasons
            .borrow()
            .get(self.season.get())
            .map(|season| season.key.clone())
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        let index = focus::item_index(focus);
        let data = ui.global::<TitleData>();

        if focus.row == self.actions_row {
            match focus::item_value(focus) {
                PLAY_KEY => self.play(None),
                LIST_KEY => data.invoke_toggle_saved(),
                PRIVACY_KEY => ui.global::<crate::DiscordData>().invoke_toggle(),
                SYNOPSIS_KEY => data.set_expanded(!data.get_expanded()),
                MORE_KEY => data.set_more_requests(data.get_more_requests().wrapping_add(1)),
                DOWNLOAD_KEY if data.get_film() && !self.episodes.is_empty() => {
                    let row = self.episodes.rows()[0].clone();

                    self.handle_download(ui, &row);
                }
                key => data.invoke_act(key),
            }
        } else if focus.row == self.trailers_row {
            if index < self.trailers.borrow().len() {
                self.play_trailer(index);
            } else {
                self.open_trailer();
            }
        } else if focus.row == self.up_next_row {
            if ui.global::<ShownTitle>().get_section() == RELATED {
                let first = usize::from(ui.global::<crate::WatchOrderData>().get_enabled());

                if index < first {
                    self.launch_order();
                } else {
                    self.open_related((index - first) as i32);
                }
            }
        } else if focus.row == self.episodes_row {
            let key = self.episodes.rows().get(index).map(|row| row.key);

            if let Some(key) = key {
                self.play(Some(key));
            }
        } else if focus.row == self.seasons_row {
            if index < selectable_seasons(data.get_header().seasons.row_count())
                && data.get_series()
            {
                self.select_season(index as i32);
            } else {
                data.invoke_play_from(-1);
            }
        } else if focus.row == self.tabs_row {
            match focus::item_value(focus) {
                SOURCE_BUTTON => data.invoke_play_from(-1),
                tab => self.select_tab(tab),
            }
        } else {
            return false;
        }
        true
    }

    fn stream_sources(
        &self,
        episode: &EpisodeRef,
        source: akaru_app::streaming::StreamingSource,
    ) -> bool {
        let Some(page) = self.me.upgrade() else {
            return false;
        };

        if !matches!(self.key, TitleKey::AniList(_)) {
            return false;
        }

        let Some(card) = self
            .episode_view()
            .snapshot()
            .iter()
            .find(|card| &card.reference == episode && card.title_key == self.key)
            .cloned()
            .or_else(|| {
                (*episode == EpisodeRef::Movie)
                    .then(|| self.selected_episode(None))
                    .flatten()
            })
            .filter(|card| card.title_key == self.key && &card.reference == episode)
        else {
            return false;
        };

        page.present_sources(card, Some(source));
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        if self.order_key(ui, pressed) {
            return Some(true);
        }

        let data = ui.global::<TitleData>();

        if data.get_alert_open() {
            if matches!(
                pressed.focus_key(),
                akaru_focus::Key::Escape | akaru_focus::Key::GoBack
            ) {
                data.set_alert_open(false);
            }
            return Some(true);
        }
        if pressed.text.eq_ignore_ascii_case("r")
            && !pressed.repeat
            && !pressed.modifiers.control
            && !pressed.modifiers.meta
            && !pressed.modifiers.alt
            && (data.get_episode_info_open() || ui.global::<crate::FocusState>().get_visible())
            && !ui.global::<FieldFocus>().get_editing()
            && ui.global::<crate::SettingsData>().get_protecting()
            && !data.get_source_drawer()
            && self.card.borrow().kind != TitleKind::Movie
        {
            let key = if data.get_episode_info_open() {
                let info = data.get_episode_info();
                (!info.watched).then_some(info.key)
            } else {
                self.focus.borrow().focus().and_then(|focus| {
                    let index = focus::item_index(focus);
                    if focus.row == self.episodes_row {
                        self.episodes
                            .rows()
                            .get(index)
                            .filter(|row| !row.watched)
                            .map(|row| row.key)
                    } else {
                        None
                    }
                })
            };
            if let Some(key) = key {
                data.set_revealed_episode(if data.get_revealed_episode() == key {
                    -1
                } else {
                    key
                });
                return Some(true);
            }
        }
        if data.get_episode_info_open() {
            let key = pressed.focus_key();

            if matches!(
                key,
                akaru_focus::Key::Escape | akaru_focus::Key::GoBack | akaru_focus::Key::Enter
            ) {
                data.set_episode_info_open(false);
            }
            return Some(key != akaru_focus::Key::Tab);
        }
        if pressed.text.eq_ignore_ascii_case("d")
            && !pressed.repeat
            && !pressed.modifiers.control
            && !pressed.modifiers.meta
            && !pressed.modifiers.alt
            && !data.get_source_drawer()
            && !ui.global::<FieldFocus>().get_editing()
            && ui.global::<crate::FocusState>().get_visible()
            && let Some(focus) = self
                .focus
                .borrow()
                .focus()
                .filter(|focus| focus.row == self.episodes_row)
            && let Some(row) = self.episodes.row_data(focus::item_index(focus))
        {
            self.handle_download(ui, &row);
            return Some(true);
        }

        if pressed.text.eq_ignore_ascii_case("i")
            && !data.get_source_drawer()
            && !ui.global::<FieldFocus>().get_editing()
            && let Some(focus) = self
                .focus
                .borrow()
                .focus()
                .filter(|focus| focus.row == self.episodes_row)
            && let Some(row) = self.episodes.rows().get(focus::item_index(focus))
            && (!row.summary.is_empty() || !row.file.is_empty())
        {
            data.set_episode_info(row.clone());
            data.set_episode_info_open(true);
            return Some(true);
        }

        if data.get_source_drawer() {
            if ui.global::<FieldFocus>().get_editing()
                && !matches!(
                    pressed.focus_key(),
                    akaru_focus::Key::Escape | akaru_focus::Key::GoBack
                )
            {
                return Some(false);
            }
            if self.streaming_keys(ui, pressed) {
                return Some(true);
            }

            let last = i32::try_from(self.source_copies.borrow().len())
                .unwrap_or_default()
                .saturating_sub(1);
            let selected = data.get_source_index();

            match pressed.focus_key() {
                akaru_focus::Key::Escape | akaru_focus::Key::GoBack => self.close_sources(),
                akaru_focus::Key::Up => data.set_source_index((selected - 1).max(0)),
                akaru_focus::Key::Down => data.set_source_index((selected + 1).min(last.max(0))),
                akaru_focus::Key::Enter => {
                    data.invoke_choose_copy(selected, pressed.modifiers.shift)
                }
                akaru_focus::Key::Space => data.invoke_choose_copy(selected, true),
                _ => return Some(false),
            }
            return Some(true);
        }

        if self.card.borrow().kind != TitleKind::Manga
            && (pressed.text.eq_ignore_ascii_case("p")
                || pressed.focus_key() == akaru_focus::Key::ContextMenu)
            && !ui.global::<FieldFocus>().get_editing()
        {
            let index = self
                .focus
                .borrow()
                .focus()
                .filter(|focus| focus.row == self.episodes_row)
                .and_then(|focus| {
                    self.episodes
                        .rows()
                        .get(focus::item_index(focus))
                        .map(|row| row.key)
                })
                .unwrap_or(-1);

            data.invoke_play_from(index);

            return Some(true);
        }

        None
    }

    fn leave(&self) {
        self.dismiss_order();
        if let Some(task) = self.related_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.dates_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.trailer_task.borrow_mut().take() {
            task.abort();
        }
        self.cancel_stream_warm();
        self.close_sources();
        self.clear_source_data();
        if let Some(task) = self.presentation_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.season_task.borrow_mut().take() {
            task.abort();
        }
    }

    fn artwork(&self, url: &str, image: &Image) {
        self.order_art(url, image);
        for model in [&self.characters, &self.related] {
            for row in 0..model.row_count() {
                if let Some(mut member) = model
                    .row_data(row)
                    .filter(|member| member.portrait_url == url)
                {
                    member.portrait = image.clone();
                    model.set_row_data(row, member);
                }
            }
        }

        for row in 0..self.up_next.row_count() {
            if let Some(mut episode) = self
                .up_next
                .row_data(row)
                .filter(|episode| episode.thumbnail_url == url)
            {
                episode.thumbnail = image.clone();
                self.up_next.set_row_data(row, episode);
            }
        }

        self.episodes.patch(|row| {
            let matches = row.thumbnail_url == url;

            if matches {
                row.thumbnail = image.clone();
            }

            matches
        });

        if let Some(ui) = self.ctx.ui.upgrade() {
            let streaming = ui.global::<crate::StreamingData>();

            if !url.is_empty() && streaming.get_episode_image_url() == url {
                streaming.set_episode_image(image.clone());
            }

            {
                let mut base = self.base_header.borrow_mut();

                if base.cover_url == url {
                    base.cover = image.clone();
                }
                if base.banner_url == url {
                    base.banner = image.clone();
                }
            }

            for row in 0..self.season_items.row_count() {
                if let Some(mut pill) = self
                    .season_items
                    .row_data(row)
                    .filter(|pill| pill.cover_url == url)
                {
                    pill.cover = image.clone();
                    self.season_items.set_row_data(row, pill);
                }
            }

            let data = ui.global::<TitleData>();
            let mut header = data.get_header();
            let mut changed = false;

            if header.cover_url == url {
                header.cover = image.clone();
                changed = true;
            }

            if header.banner_url == url {
                header.banner = image.clone();
                changed = true;
            }

            if changed {
                data.set_header(header);
            }
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<TitleData>().get_scroll())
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

struct SeasonWatch {
    number: Option<u32>,
    resumes: bool,
    watched: Vec<bool>,
}

fn season_watch(ctx: &Context, card: &Card, season: &ServerSeason) -> SeasonWatch {
    let episodes = season.episodes.snapshot();
    let watched: Vec<_> = episodes
        .iter()
        .map(|episode| watched_episode(&ctx.app, card, episode))
        .collect();
    let resumes = card.progress.as_ref().is_some_and(|progress| {
        episodes
            .iter()
            .zip(&watched)
            .any(|(episode, watched)| !watched && episode.reference == progress.episode)
    });

    SeasonWatch {
        number: season.number,
        resumes,
        watched,
    }
}

fn next_season(seasons: &[SeasonWatch]) -> Option<usize> {
    let mut regular: Vec<_> = seasons
        .iter()
        .enumerate()
        .filter(|(_, season)| season.number.is_some_and(|number| number > 0))
        .collect();

    regular.sort_by_key(|(_, season)| season.number);

    let episodes: Vec<_> = regular
        .iter()
        .flat_map(|(index, season)| season.watched.iter().map(|watched| (*index, *watched)))
        .collect();
    let after_last_watched = episodes
        .iter()
        .rposition(|(_, watched)| *watched)
        .map_or(0, |last| last + 1);

    let next = episodes[after_last_watched..]
        .first()
        .or_else(|| episodes.iter().find(|(_, watched)| !watched))
        .map(|(index, _)| *index);

    next.filter(|index| seasons[*index].resumes)
        .or_else(|| seasons.iter().position(|season| season.resumes))
        .or(next)
}

pub(crate) fn season_index<'a>(
    seasons: impl Iterator<Item = (&'a TitleKey, Option<u32>)>,
    saved: Option<&TitleKey>,
) -> usize {
    let mut first = None;

    for (index, (key, number)) in seasons.enumerate() {
        if saved == Some(key) {
            return index;
        }
        if number == Some(1) && first.is_none() {
            first = Some(index);
        }
    }
    first.unwrap_or_default()
}

fn selectable_seasons(count: usize) -> usize {
    if count > 1 { count } else { 0 }
}

fn season_kind_flags(season: &ServerSeason) -> (bool, bool) {
    let lower = season.name.trim().to_ascii_lowercase();
    let is_all = season.number.is_none() && matches!(lower.as_str(), "all" | "all seasons");
    let is_specials = season.number == Some(0) || matches!(lower.as_str(), "specials" | "extras");

    (is_all, is_specials)
}

fn is_generic_season_name(name: &str, number: Option<u32>) -> bool {
    let trimmed = name.trim();

    if trimmed.is_empty() {
        return true;
    }

    let lower = trimmed.to_ascii_lowercase();

    if matches!(
        lower.as_str(),
        "specials" | "extras" | "all" | "all seasons"
    ) {
        return true;
    }

    number.is_some_and(|n| {
        lower == format!("season {n}")
            || lower == format!("series {n}")
            || lower == format!("s{n}")
            || lower == format!("s{n:02}")
    })
}

fn season_has_own_fields(season: &ServerSeason, base: &TitleHeader) -> bool {
    let meta = &season.metadata;
    let distinct_overview = meta
        .overview
        .as_deref()
        .map(str::trim)
        .is_some_and(|text| !text.is_empty() && text != base.synopsis.as_str().trim());
    let custom_title = meta.title.as_deref().map(str::trim).is_some_and(|title| {
        !is_generic_season_name(title, season.number)
            && !title.eq_ignore_ascii_case(base.title.as_str())
    });

    meta.has_art()
        || distinct_overview
        || custom_title
        || meta.year.is_some()
        || meta.air_date.as_deref().is_some_and(|s| !s.is_empty())
}

fn season_has_pill_metadata(season: &ServerSeason, base: &TitleHeader) -> bool {
    let (is_all, is_specials) = season_kind_flags(season);

    if is_all {
        return false;
    }
    if is_specials {
        return season.metadata.has_art();
    }

    season_has_own_fields(season, base)
}

fn season_overrides_header(season: &ServerSeason, base: &TitleHeader) -> bool {
    let (is_all, is_specials) = season_kind_flags(season);

    if is_all {
        return false;
    }
    if is_specials {
        return season.metadata.has_art();
    }

    season_has_own_fields(season, base)
}

fn season_subtitle(season: &ServerSeason, base: &TitleHeader) -> Option<String> {
    let candidate = season
        .metadata
        .title
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .or_else(|| {
            let name = season.name.trim();
            (!name.is_empty()).then_some(name)
        })?;

    (!candidate.eq_ignore_ascii_case(base.title.as_str())).then(|| candidate.to_owned())
}

fn season_release_text(meta: &akaru_app::SeasonMetadata) -> Option<String> {
    if let Some(air_date) = meta
        .air_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if air_date.len() >= 4
            && air_date.as_bytes()[..4]
                .iter()
                .all(|byte| byte.is_ascii_digit())
            && air_date.as_bytes().get(4) == Some(&b'-')
        {
            return Some(air_date[..4].to_owned());
        }

        return Some(air_date.to_owned());
    }

    meta.year.map(|year| year.to_string())
}

fn season_pill_detail(season: &ServerSeason) -> String {
    let (is_all, _) = season_kind_flags(season);
    let count = season.metadata.episode_count.or_else(|| {
        u32::try_from(season.episodes.snapshot().len())
            .ok()
            .filter(|&n| n > 0)
    });
    let count_text = count.map(|n| format!("{n} {}", if n == 1 { "episode" } else { "episodes" }));

    if is_all {
        return count_text.unwrap_or_default();
    }

    let year_text = season
        .metadata
        .year
        .map(|year| year.to_string())
        .or_else(|| season_release_text(&season.metadata));

    match (year_text, count_text) {
        (Some(year), Some(ep)) => format!("{year} · {ep}"),
        (Some(year), None) => year,
        (None, Some(ep)) => ep,
        (None, None) => String::new(),
    }
}

fn season_badge(season: &ServerSeason) -> String {
    let (is_all, is_specials) = season_kind_flags(season);

    if is_all {
        return "All".to_owned();
    }
    if is_specials {
        return "S".to_owned();
    }

    season.number.map(|n| n.to_string()).unwrap_or_default()
}

fn season_artwork_url(ctx: &Context, season: &ServerSeason, path: &str, kind: Kind) -> String {
    if path.is_empty() {
        return String::new();
    }

    if matches!(season.key, TitleKey::Server { .. }) {
        return ctx.cards.artwork.key(&season.key, Some(path), kind);
    }

    if path.starts_with('/') && !path.starts_with("//") {
        let episodes = season.episodes.snapshot();
        let server = episodes.iter().find_map(|episode| {
            episode.availability.iter().find_map(|source| match source {
                Availability::ServerItem { server, .. } => Some(server),
                _ => None,
            })
        });

        return ctx.cards.artwork.server_key(path, kind, server);
    }

    ctx.cards.artwork.key(&season.key, Some(path), kind)
}

fn build_season_pill(ctx: &Context, season: &ServerSeason, base: &TitleHeader) -> SeasonPill {
    let label = season
        .metadata
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty() && !is_generic_season_name(title, season.number))
        .or_else(|| {
            let trimmed = season.name.trim();
            (!trimmed.is_empty()).then_some(trimmed)
        })
        .map(str::to_owned)
        .unwrap_or_else(|| match season.number {
            Some(0) => "Specials".to_owned(),
            Some(n) => format!("Season {n}"),
            None => "Season".to_owned(),
        });
    let cover_url = season
        .metadata
        .poster
        .as_deref()
        .map(|path| season_artwork_url(ctx, season, path, Kind::Cover))
        .unwrap_or_default();
    let cover = if cover_url.is_empty() {
        Image::default()
    } else {
        ctx.cards.artwork.image(&cover_url, Kind::Cover)
    };

    SeasonPill {
        label: label.into(),
        detail: season_pill_detail(season).into(),
        badge: season_badge(season).into(),
        cover,
        cover_url: cover_url.into(),
        has_metadata: season_has_pill_metadata(season, base),
    }
}

fn season_unseen_for_spoilers(
    app: &akaru_app::App,
    card: &Card,
    season: &ServerSeason,
    episodes: &[EpisodeCard],
) -> bool {
    if card.watched || season.number == Some(1) {
        return false;
    }

    let any_watched = episodes
        .iter()
        .any(|episode| watched_episode(app, card, episode));
    let any_progress = card
        .progress
        .as_ref()
        .is_some_and(|progress| episodes.iter().any(|ep| ep.reference == progress.episode));

    !any_watched && !any_progress
}

#[cfg(test)]
mod tests {
    use akaru_app::{ArtworkSet, CustomItemId, ExtensionId, MediaDuration, Progress};

    use super::*;

    #[test]
    fn rows_follow_the_order_of_the_form() {
        let row = |id| Row::new(focus::row(id), Flow::Horizontal, focus::indexed(1));
        let ids = |rows: &[Row]| rows.iter().map(|row| row.id).collect::<Vec<_>>();
        let mut rows = [row(1), row(3), row(2), row(5)];

        order_rows(&mut rows, &[]);

        assert_eq!(ids(&rows), [1, 3, 2, 5].map(focus::row));

        order_rows(&mut rows, &[1, 3, 5, 2]);

        assert_eq!(ids(&rows), [1, 3, 5, 2].map(focus::row));
    }

    #[test]
    fn title_toolbar_follows_the_visible_header_actions() {
        let keys = toolbar_keys(true, true, true, true);

        assert_eq!(keys.collect::<Vec<_>>(), [36, 0, 4, 3, 35, 37]);
        assert_eq!(
            toolbar_keys(false, false, false, false).collect::<Vec<_>>(),
            [3, 37]
        );
    }

    #[test]
    fn primary_action_names_the_selected_episode_and_source() {
        let episode = EpisodeRef::Main { number: 4 };

        assert_eq!(
            primary_label(false, Some(1), &episode, true, false),
            "Resume S1 E4"
        );
        assert_eq!(primary_label(false, None, &episode, false, false), "Play");
        assert_eq!(
            primary_label(true, None, &EpisodeRef::Movie, true, false),
            "Resume"
        );
        assert_eq!(
            primary_label(false, Some(2), &episode, true, true),
            "Watch again"
        );
        assert_eq!(display_source("Home server · Plex"), "Plex · Home server");
        assert_eq!(
            display_source("Family · Room · Jellyfin"),
            "Jellyfin · Family · Room"
        );
        assert_eq!(display_source("This device"), "This device");
    }

    #[test]
    fn cached_air_dates_only_reach_matching_numbered_episodes() {
        let dates = HashMap::from([(1, "Dec 2, 2026".to_owned())]);
        let mut row = EpisodeRow {
            number: 1,
            label: "Episode 1".into(),
            length: "24m".into(),
            ..Default::default()
        };

        assert!(set_date(&mut row, &dates));
        assert_eq!(
            (row.length.as_str(), row.date.as_str()),
            ("24m", "Dec 2, 2026")
        );

        row.label = "Special".into();

        assert!(!set_date(&mut row, &dates));
    }

    #[test]
    fn title_opens_on_the_season_to_continue() {
        let season = |number, resumes, watched: &[bool]| SeasonWatch {
            number,
            resumes,
            watched: watched.to_vec(),
        };
        let specials = || season(Some(0), false, &[false]);
        let finished = |number| season(Some(number), false, &[true, true]);
        let fresh = |number| season(Some(number), false, &[false, false]);
        let started = |number| season(Some(number), false, &[true, false]);

        assert_eq!(next_season(&[finished(1), started(2)]), Some(1));
        assert_eq!(next_season(&[finished(1), fresh(2)]), Some(1));
        assert_eq!(next_season(&[specials(), fresh(1), fresh(2)]), Some(1));
        assert_eq!(next_season(&[fresh(2), finished(1)]), Some(0));
        assert_eq!(next_season(&[started(1), started(2)]), Some(1));
        assert_eq!(next_season(&[started(1), finished(2)]), Some(0));
        assert_eq!(next_season(&[specials(), finished(1), finished(2)]), None);

        let resumed = season(Some(1), true, &[true, false]);
        let resumed_special = season(Some(0), true, &[false]);

        assert_eq!(next_season(&[resumed, fresh(2)]), Some(0));
        assert_eq!(next_season(&[resumed_special, fresh(1)]), Some(0));
        assert_eq!(next_season(&[]), None);
    }

    #[test]
    fn back_restores_season_by_key_after_reorder_or_falls_back_when_removed() {
        let key = |id: &str| TitleKey::Custom {
            source: ExtensionId::new("fixture"),
            item: CustomItemId::new(id),
        };
        let (special, one, two) = (key("extras"), key("one"), key("two"));

        let seasons = [(&special, None), (&one, Some(1)), (&two, Some(2))];

        assert_eq!(season_index(seasons.into_iter(), Some(&two)), 2);
        assert_eq!(season_index(seasons.into_iter().rev(), Some(&two)), 0);
        assert_eq!(season_index(seasons.into_iter(), Some(&special)), 0);
        assert_eq!(season_index(seasons.into_iter().take(2), Some(&two)), 1);
        assert_eq!(season_index(seasons.into_iter(), None), 1);
        assert_eq!(season_index(std::iter::empty(), Some(&two)), 0);
    }

    #[test]
    fn only_alternate_seasons_add_keyboard_stops() {
        assert_eq!(selectable_seasons(0), 0);
        assert_eq!(selectable_seasons(1), 0);
        assert_eq!(selectable_seasons(2), 2);
        assert_eq!(selectable_seasons(12), 12);
    }

    fn card(progress: Option<u32>, watched: bool) -> Card {
        Card {
            key: TitleKey::Custom {
                source: ExtensionId::new("akaru-synthetic"),
                item: CustomItemId::new("1"),
            },
            title: "Title".to_owned(),
            kind: TitleKind::Anime,
            year: 2026,
            score: None,
            artwork: ArtworkSet::default(),
            genres: Vec::new(),
            episode_count: 12,
            watched,
            progress: progress.map(|number| Progress {
                episode: EpisodeRef::Main { number },
                position: MediaDuration::from_millis(0),
                duration: MediaDuration::from_millis(1),
            }),
            playable_sources: Vec::new(),
            server_copy: None,
            episode: None,
        }
    }

    #[test]
    fn episodes_before_the_resume_point_count_as_watched() {
        let resuming = card(Some(3), false);

        assert!(is_watched(&resuming, &EpisodeRef::Main { number: 2 }));
        assert!(!is_watched(&resuming, &EpisodeRef::Main { number: 3 }));
        assert!(is_watched(
            &card(None, true),
            &EpisodeRef::Main { number: 9 }
        ));
        assert!(!is_watched(
            &card(None, false),
            &EpisodeRef::Main { number: 1 }
        ));
    }

    #[test]
    fn episode_grid_columns_follow_breakpoints() {
        assert_eq!(episode_columns(900.0), 1);
        assert_eq!(episode_columns(1024.0), 1);
        assert_eq!(episode_columns(1199.0), 1);
        assert_eq!(episode_columns(1200.0), 2);
        assert_eq!(episode_columns(1280.0), 2);
        assert_eq!(episode_columns(1600.0), 2);
        assert_eq!(episode_columns(1920.0), 2);
        assert_eq!(episode_columns(2560.0), 2);
    }

    #[test]
    fn only_page_actions_get_buttons() {
        let key = card(None, false).key;

        assert_eq!(
            action_key(&MediaAction::MarkWatched { key: key.clone() }),
            Some(2)
        );
        assert_eq!(action_key(&MediaAction::Delete { key: key.clone() }), None);
        assert_eq!(action_key(&MediaAction::OpenTitle { key }), None);
    }

    #[test]
    fn specials_and_all_keep_show_header_unless_specials_have_own_art() {
        let app = akaru_app::App::synthetic().unwrap();
        let scope = || app.home().aired_recently;
        let base = TitleHeader {
            title: "Starlight".into(),
            synopsis: "Show overview".into(),
            ..Default::default()
        };
        let all = ServerSeason {
            key: card(None, false).key,
            number: None,
            name: "All".to_owned(),
            metadata: akaru_app::SeasonMetadata {
                overview: Some("Ignored".to_owned()),
                ..Default::default()
            },
            episodes: scope(),
        };
        let bare_specials = ServerSeason {
            key: card(None, false).key,
            number: Some(0),
            name: "Specials".to_owned(),
            metadata: akaru_app::SeasonMetadata {
                overview: Some("Specials text without art".to_owned()),
                year: Some(2024),
                ..Default::default()
            },
            episodes: scope(),
        };
        let art_specials = ServerSeason {
            metadata: akaru_app::SeasonMetadata {
                poster: Some("https://example.test/specials.jpg".to_owned()),
                ..bare_specials.metadata.clone()
            },
            ..bare_specials.clone()
        };
        let bare_season = ServerSeason {
            key: card(None, false).key,
            number: Some(2),
            name: "Season 2".to_owned(),
            metadata: akaru_app::SeasonMetadata::default(),
            episodes: scope(),
        };
        let rich_season = ServerSeason {
            key: card(None, false).key,
            number: Some(2),
            name: "The Storm Gate".to_owned(),
            metadata: akaru_app::SeasonMetadata {
                title: Some("The Storm Gate".to_owned()),
                year: Some(2024),
                episode_count: Some(12),
                ..Default::default()
            },
            episodes: scope(),
        };

        assert!(!season_has_pill_metadata(&all, &base));
        assert!(!season_overrides_header(&all, &base));
        assert!(!season_has_pill_metadata(&bare_specials, &base));
        assert!(!season_overrides_header(&bare_specials, &base));
        assert!(season_has_pill_metadata(&art_specials, &base));
        assert!(season_overrides_header(&art_specials, &base));
        assert!(!season_has_pill_metadata(&bare_season, &base));
        assert!(!season_overrides_header(&bare_season, &base));
        assert!(season_has_pill_metadata(&rich_season, &base));
        assert!(season_overrides_header(&rich_season, &base));
        assert_eq!(season_pill_detail(&rich_season), "2024 · 12 episodes");
        assert_eq!(season_badge(&rich_season), "2");
        assert_eq!(season_badge(&bare_specials), "S");
        assert_eq!(season_badge(&all), "All");
    }

    #[test]
    fn season_spoiler_mask_protects_unwatched_later_seasons_only() {
        let app = akaru_app::App::synthetic().unwrap();
        let make_ep = |n| EpisodeCard {
            title_key: card(None, false).key,
            reference: EpisodeRef::Main { number: n },
            season: None,
            title: format!("Episode {n}"),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: Vec::new(),
        };
        let s1 = ServerSeason {
            key: card(None, false).key,
            number: Some(1),
            name: "Season 1".to_owned(),
            metadata: Default::default(),
            episodes: app.home().aired_recently,
        };
        let s2 = ServerSeason {
            key: card(None, false).key,
            number: Some(2),
            name: "Season 2".to_owned(),
            metadata: Default::default(),
            episodes: app.home().aired_recently,
        };
        let episodes = [make_ep(1)];

        assert!(!season_unseen_for_spoilers(
            &app,
            &card(None, false),
            &s1,
            &episodes
        ));
        assert!(season_unseen_for_spoilers(
            &app,
            &card(None, false),
            &s2,
            &episodes
        ));
        assert!(!season_unseen_for_spoilers(
            &app,
            &card(Some(1), false),
            &s2,
            &episodes
        ));
        assert!(!season_unseen_for_spoilers(
            &app,
            &card(None, true),
            &s2,
            &episodes
        ));
    }
}
