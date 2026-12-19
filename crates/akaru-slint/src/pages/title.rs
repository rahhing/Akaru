mod alerts;
mod episodes;
mod streaming;
pub(crate) mod watch_order;

use std::{
    cell::{Cell, RefCell},
    num::NonZeroUsize,
    rc::{Rc, Weak},
};

use akaru_app::{
    ActionOutcome, Availability, Card, CopyLocation, EpisodeCard, EpisodeCopy, EpisodeRef,
    ItemAction, MediaAction, ServerSeason, SourcePin, TitleKey, TitleKind, TitleView, View,
};
use akaru_focus::{Flow, Focus, Row, RowId, Target};
pub use episodes::episode_columns;
use episodes::{episode_key, is_watched, place_label, set_copies, watched_episode};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{
    Context, Controller, Saved,
    downloads::live::{LiveDownloads, Transfer},
    logical_width,
};
use crate::{
    ActionItem, AppWindow, DownloadPhase, Episode, EpisodeRow, EpisodeSourceRow, FieldFocus, Ids,
    SeasonPill, StreamingData, TitleData, TitleHeader, TitlePersonRow,
    artwork::Kind,
    cards::episode_label,
    diff_model::{Binding, DiffModel, RowChange, bind},
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::{Page, PlayRequest},
};

const PLAY_KEY: i32 = 0;
const SOURCES_KEY: i32 = 30;
const AUTO_DOWNLOADER_KEY: i32 = 31;
const TRAILER_KEY: i32 = 32;
const WATCH_ORDER_KEY: i32 = 33;
const ALERT_KEY: i32 = 34;
const PRIVACY_KEY: i32 = 35;
const UP_NEXT: usize = 4;

// Follow the visual order of the title toolbar, including its dynamic actions.
fn toolbar_keys(
    actions: impl Iterator<Item = i32>,
    watch_order: bool,
    alert: bool,
    sources: bool,
) -> impl Iterator<Item = i32> {
    actions
        .chain(watch_order.then_some(WATCH_ORDER_KEY))
        .chain(alert.then_some(ALERT_KEY))
        .chain(sources.then_some(SOURCES_KEY))
}

pub fn action_key(action: &MediaAction) -> Option<i32> {
    match action {
        MediaAction::MarkWatched { .. } | MediaAction::MarkUnwatched { .. } => Some(2),
        MediaAction::AddToList { .. } => Some(3),
        MediaAction::Download { .. } => Some(4),
        MediaAction::Request { .. } => Some(6),
        MediaAction::ShareToWatchTogether { .. } => Some(7),
        MediaAction::OpenTitle { .. }
        | MediaAction::Play { .. }
        | MediaAction::Match { .. }
        | MediaAction::Delete { .. } => None,
    }
}

fn action_label(action: &MediaAction) -> &'static str {
    match action {
        MediaAction::MarkWatched { .. } => "Mark as watched",
        MediaAction::MarkUnwatched { .. } => "Mark as unwatched",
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

        let initial_season = season_index(
            seasons.iter().map(|season| (&season.key, season.number)),
            saved_season,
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

        data.set_header(header);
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
        controller.load_season_metadata();
        controller.load_trailers();

        let content = controller.focus.borrow().content();
        let header = data.get_header();
        let key = if header.kind == "Movie"
            && (header.playable || ui.global::<StreamingData>().get_available())
        {
            PLAY_KEY
        } else {
            SOURCES_KEY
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
                controller.bind_episodes(usize::try_from(index).unwrap_or_default());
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

    fn load_presentation(self: &Rc<Self>) {
        if self.ctx.offline.get() || self.card.borrow().kind == TitleKind::Manga {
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
        let offline = self.ctx.offline.get();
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
        let rich = multi_season
            && seasons
                .iter()
                .any(|season| season_has_pill_metadata(season, &base));

        if rich {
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

        if multi_season && let Some(season) = seasons.get(active_index) {
            if season_overrides_header(season, &base) {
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
        }

        ui.global::<TitleData>().set_header(header);
    }

    fn load_trailers(self: &Rc<Self>) {
        let card = self.card.borrow();

        if self.ctx.offline.get()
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
                                format!("{name}  ·  {}:{:02}", seconds / 60, seconds % 60).into()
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
                        _ => controller.ctx.toast("Couldn't open the trailer"),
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
                        .map(|reason| capitalized(&reason.to_string()))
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
                    label: "Auto-downloader rule".into(),
                    enabled: true,
                    reason: "".into(),
                },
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
            self.ctx.toast(&capitalized(&reason.to_string()));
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
                    Ok(ActionOutcome::DownloadQueued { .. }) => {
                        controller.ctx.toast("Download queued");
                    }
                    Ok(ActionOutcome::Navigate { route }) => match Page::from_route(route) {
                        Ok(page) => controller.ctx.open(page),
                        Err(reason) => controller.ctx.toast(&capitalized(&reason.to_string())),
                    },
                    Err(error) => controller.ctx.toast(&capitalized(&error.to_string())),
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
        self.ctx.toast(if watched {
            "Marked as watched"
        } else {
            "Marked as unwatched"
        });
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

    fn bind_episodes(&self, index: usize) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<TitleData>().set_revealed_episode(-1);
        }
        self.season.set(index);

        let cards = self.ctx.cards.clone();
        let card = self.card.borrow().clone();
        let app = self.ctx.app.clone();
        let downloads = self.downloads.clone();
        let view = self.episode_view();

        self.binding.borrow_mut().take();
        *self.binding.borrow_mut() = bind(&self.episodes, &view, move |episode| {
            let watched = watched_episode(&app, &card, &episode);
            let mut row = cards.episode_row(&episode, watched);

            row.key = episode_key(&cards, &episode);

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

    fn download_episode(self: &Rc<Self>, chosen: i32) {
        let Some(mut episode) = self.selected_episode(Some(chosen)) else {
            return;
        };

        episode.title_key = self.key.clone();
        self.set_episode_pending(chosen, DownloadPhase::Queued);

        let app = self.ctx.app.clone();
        let series_title = self.card.borrow().title.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.download_episode(&episode, Some(&series_title)).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(_) => {
                        controller.ctx.toast("Download queued");
                    }
                    Err(error) => {
                        controller.set_episode_pending(chosen, DownloadPhase::Rejected);
                        controller.ctx.toast(&capitalized(&error.to_string()));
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
                    Some(season) => app.download_season(&key, &season).await,
                    None => app.download_title(key).await,
                }
            },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(outcomes) => {
                        controller.ctx.toast(&format!(
                            "Queued {} download{}",
                            outcomes.len(),
                            if outcomes.len() == 1 { "" } else { "s" }
                        ));
                    }
                    Err(error) => controller.ctx.toast(&capitalized(&error.to_string())),
                }
            },
        );
    }

    fn selected_episode(&self, chosen: Option<i32>) -> Option<EpisodeCard> {
        let card = self.card.borrow();
        let episodes = self.episode_cards();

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
                        playable().find(|episode| episode.reference == progress.episode)
                    })
                    .or_else(|| {
                        playable().find(|episode| !watched_episode(&self.ctx.app, &card, episode))
                    })
                    .or_else(|| playable().next())
                    .or_else(|| {
                        matches!(card.key, TitleKey::AniList(_))
                            .then(|| {
                                episodes
                                    .iter()
                                    .find(|episode| !watched_episode(&self.ctx.app, &card, episode))
                                    .or_else(|| episodes.first())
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
            self.ctx.toast("No source is available for this title");
            return;
        };

        if self.ctx.offline.get()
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
            && !self.ctx.offline.get();
        let prefer_streaming = streaming
            && ((!self.ctx.app.is_offline_mode() && self.has_stream_preference(&episode))
                || self.ctx.app.episode_copies(&episode).is_empty());

        if prefer_streaming && let Some(page) = self.me.upgrade() {
            // A provider lookup is not permission to pick an arbitrary release or
            // start a transfer. Only an explicit result starts a non-library stream.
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
            self.ctx.toast("No episode is available for this title.");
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

    // The preview, active episode, and copy list always advance together. Reuse
    // this path for episode changes without throwing away the user's filters.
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
        self.close_stream_options();
        if let Some(task) = self.source_task.borrow_mut().take() {
            task.abort();
        }

        self.source_episode.borrow_mut().take();
        self.source_owner.borrow_mut().take();
        self.source_copies.borrow_mut().clear();
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<TitleData>();

            if data.get_source_drawer() && ui.global::<FieldFocus>().get_editing() {
                ui.invoke_reclaim_keys();
            }
            data.set_source_drawer(false);
            data.set_source_unseen(false);
            data.set_source_episode("".into());
            data.set_source_label("".into());
            data.set_source_rows(ModelRc::default());
        }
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
        self.rebuild();
    }

    fn rebuild(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let shell = ui.global::<crate::ShellLayout>();

        let width = logical_width(&ui) - shell.get_left() - shell.get_right();
        let columns = NonZeroUsize::new(episode_columns(width)).unwrap_or(NonZeroUsize::MIN);
        let header = ui.global::<TitleData>().get_header();
        let seasons = selectable_seasons(header.seasons.row_count());
        let is_manga = self.card.borrow().kind == TitleKind::Manga;

        let sources =
            !is_manga && (header.playable || ui.global::<StreamingData>().get_available());
        let movie_poster = self.card.borrow().kind == TitleKind::Movie && sources;

        let keys = movie_poster
            .then_some(PLAY_KEY)
            .into_iter()
            .chain((!header.trailer_url.is_empty()).then_some(TRAILER_KEY))
            .chain(toolbar_keys(
                self.action_items
                    .iter()
                    .filter(|item| item.enabled)
                    .map(|item| item.key)
                    .chain(
                        ui.global::<crate::DiscordData>()
                            .get_enabled()
                            .then_some(PRIVACY_KEY),
                    ),
                ui.global::<crate::WatchOrderData>().get_enabled(),
                ui.global::<TitleData>().get_can_alert(),
                sources,
            ));
        let actions = focus::keyed(keys);

        let rows = [
            Row::new(self.actions_row, Flow::Horizontal, actions),
            Row::new(
                self.trailers_row,
                Flow::Vertical,
                focus::indexed(self.trailers.borrow().len()),
            ),
            Row::new(self.tabs_row, Flow::Horizontal, focus::indexed(0)),
            Row::new(self.seasons_row, Flow::Horizontal, focus::indexed(seasons)),
            Row::new(
                self.up_next_row,
                Flow::Horizontal,
                focus::indexed(self.up_next.row_count()),
            ),
            Row::new(
                self.episodes_row,
                Flow::Grid { columns },
                focus::indexed(self.episodes.len()),
            ),
        ];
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

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        let index = focus::item_index(focus);

        if focus.row == self.actions_row {
            let key = focus::item_value(focus);

            if key == PLAY_KEY {
                self.play(None);
            } else if key == TRAILER_KEY {
                self.open_trailer();
            } else if key == PRIVACY_KEY {
                _ui.global::<crate::DiscordData>().invoke_toggle();
            } else if key == ALERT_KEY {
                _ui.global::<TitleData>().invoke_edit_alert();
            } else if key == SOURCES_KEY {
                if let Some(page) = self.me.upgrade() {
                    page.open_sources(None);
                }
            } else if let Some(ui) = self.ctx.ui.upgrade() {
                ui.global::<TitleData>().invoke_act(key);
            }
            return true;
        }

        if focus.row == self.trailers_row {
            self.play_trailer(index);
            return true;
        }

        if focus.row == self.up_next_row {
            let key = self.up_next.row_data(index).map(|episode| episode.key);

            if let Some(key) = key {
                self.play(Some(key));
            }
            return true;
        }

        if focus.row == self.episodes_row {
            let key = self.episodes.rows().get(index).map(|row| row.key);

            if let Some(key) = key {
                self.play(Some(key));
            }
            return true;
        }

        if focus.row == self.seasons_row {
            if let Some(ui) = self.ctx.ui.upgrade() {
                ui.global::<TitleData>()
                    .set_season(i32::try_from(index).unwrap_or_default());
                self.bind_episodes(index);
            }

            return true;
        }

        focus.row == self.tabs_row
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
                    } else if focus.row == self.up_next_row {
                        self.up_next
                            .row_data(index)
                            .filter(|row| row.unseen)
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
            && !row.summary.is_empty()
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
                akaru_focus::Key::Enter => data.invoke_choose_copy(selected, false),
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
        if let Some(task) = self.trailer_task.borrow_mut().take() {
            task.abort();
        }
        self.cancel_stream_warm();
        self.close_sources();
        if let Some(task) = self.presentation_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.season_task.borrow_mut().take() {
            task.abort();
        }
    }

    fn artwork(&self, url: &str, image: &Image) {
        self.order_art(url, image);
        for row in 0..self.characters.row_count() {
            if let Some(mut member) = self
                .characters
                .row_data(row)
                .filter(|member| member.portrait_url == url)
            {
                member.portrait = image.clone();
                self.characters.set_row_data(row, member);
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

pub fn capitalized(text: &str) -> String {
    let mut characters = text.chars();

    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

// Server ordering may change while the player is open. Resolve the saved key
// before binding the episode model so focus never targets a different season.
fn season_index<'a>(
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

// A single season is descriptive text in the section header, not a keyboard target.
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
    let count_text = count.map(|n| format!("{n} ep"));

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
    fn title_toolbar_separates_auto_downloader_and_alert_in_visual_order() {
        let keys = toolbar_keys([AUTO_DOWNLOADER_KEY, 4].into_iter(), true, true, true);

        assert_eq!(keys.collect::<Vec<_>>(), [31, 4, 33, 34, 30]);

        let keys = toolbar_keys([AUTO_DOWNLOADER_KEY].into_iter(), true, false, false);

        assert_eq!(keys.collect::<Vec<_>>(), [31, 33]);

        let keys = toolbar_keys(std::iter::empty(), false, true, true);

        assert_eq!(keys.collect::<Vec<_>>(), [34, 30]);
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
        assert_eq!(episode_columns(1280.0), 2);
        assert_eq!(episode_columns(1600.0), 3);
        assert_eq!(episode_columns(1920.0), 4);
        assert_eq!(episode_columns(2560.0), 4);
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
    fn reasons_read_as_sentences() {
        assert_eq!(
            capitalized("the title has no source"),
            "The title has no source"
        );
        assert_eq!(capitalized(""), "");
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
        assert_eq!(season_pill_detail(&rich_season), "2024 · 12 ep");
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
