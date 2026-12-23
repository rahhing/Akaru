use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    Availability, EpisodeCard, EpisodeRef, SettingsTab, TitleKey,
    streaming::{
        BatchFilter, OnlineQuery, OnlineStream, StreamSelection, StreamingEpisode,
        StreamingEpisodeMapping, StreamingError, StreamingProvider, StreamingSource, TorrentFile,
        TorrentQuery, TorrentRelease, TorrentSort,
    },
};
use akaru_focus::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, DownloadPhase, ReleaseFacts, SettingsData, StreamRow, StreamingData, TitleData,
    keys::Pressed,
    navigation::{ExtensionShelf, Page, PlayRequest, StreamingPlay},
    pages::{downloads::live::Transfer, title::TitleController},
};

const RELEASE_LIMIT: usize = 128;
const REFINE_DELAY: Duration = Duration::from_millis(330);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Search {
    Open,
    Refine,
    Refresh,
}

// A failed preparation can reopen this title controller. Remember the user's
// filters for that exact episode, not a stream URL, release or account secret.
struct Retry {
    owner: akaru_app::ProfileId,
    episode: EpisodeRef,
    source: StreamingSource,
    providers: Vec<String>,
    dub: bool,
    query: SharedString,
    group: SharedString,
    resolution: SharedString,
    wide: bool,
    smart: bool,
    best: bool,
    batch: i32,
    sort: i32,
    descending: bool,
}

#[derive(Default)]
pub(super) struct State {
    retry: RefCell<Option<Retry>>,
    providers: RefCell<Vec<StreamingProvider>>,
    online: RefCell<Vec<OnlineStream>>,
    releases: RefCell<Vec<TorrentRelease>>,
    release_notice: RefCell<String>,
    release_order: RefCell<Vec<usize>>,
    files: RefCell<Option<(TorrentRelease, Vec<TorrentFile>)>>,
    saved_providers: RefCell<Vec<String>>,
    provider_unavailable: Cell<bool>,
    debrid_connected: Cell<bool>,
    confirm_transfer: Cell<Option<i32>>,
    generation: Cell<u64>,
    task: RefCell<Option<tokio::task::AbortHandle>>,
    warm: RefCell<Option<tokio::task::AbortHandle>>,
}

impl TitleController {
    pub(super) fn connect_streaming(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<StreamingData>();

        self.close_stream_options();

        let weak = Rc::downgrade(self);

        data.on_select(move |tab| {
            if let Some(page) = weak.upgrade() {
                page.stream_tab(tab);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close_browser(move || {
            if let Some(page) = weak.upgrade() {
                page.close_sources();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_episode(move |number| {
            if let Some(page) = weak.upgrade() {
                page.switch_episode(number);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_provider(move |index| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();

            if index < 0
                || index as usize >= data.get_providers().row_count()
                || data.get_file_picker()
                || data.get_provider_index() == index
            {
                return;
            }
            page.streaming.provider_unavailable.set(false);
            data.set_provider_index(index);
            if data.get_tab() == 1 {
                page.read_mapping(&ui);
            }
            page.refresh_streams(Search::Open);
        });

        let weak = Rc::downgrade(self);

        data.on_additional_provider(move |index| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();

            if data.get_tab() < 2
                || !data.get_search_across()
                || data.get_file_picker()
                || data.get_provider_index() == index
            {
                return;
            }

            let additional = data.get_additional_providers();
            if let Ok(index) = usize::try_from(index)
                && let Some(enabled) = additional.row_data(index)
            {
                additional.set_row_data(index, !enabled);
                page.refresh_streams(Search::Refine);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_language(move |dub| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();
            if data.get_tab() == 1 {
                data.set_dub(dub);
                page.read_mapping(&ui);
                page.refresh_streams(Search::Open);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_auto_select_play(move || {
            if let Some(page) = weak.upgrade() {
                page.play_best_match();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search(move || {
            if let Some(page) = weak.upgrade() {
                page.streaming.provider_unavailable.set(false);
                page.refresh_streams(Search::Refresh);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_refine(move || {
            if let Some(page) = weak.upgrade() {
                page.refresh_streams(Search::Refine);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_sort_releases(move |sort| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();
            if !data.get_busy()
                && !data.get_file_picker()
                && data.get_tab() > 1
                && (0..=4).contains(&sort)
                && !page.streaming.releases.borrow().is_empty()
            {
                data.set_sort_descending(
                    sort == 0 || sort != data.get_release_sort() || !data.get_sort_descending(),
                );
                data.set_release_sort(sort);
                data.set_focused_result(-1);
                page.publish_releases(&data);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_back_to_releases(move || {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();
            if data.get_file_picker() {
                page.cancel_stream_task();
                page.streaming.files.borrow_mut().take();
                data.set_file_picker(false);
                data.set_focused_result(-1);
                page.publish_releases(&data);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_choose(move |index, secondary| {
            if let Some(page) = weak.upgrade() {
                page.choose_stream(index, secondary);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_download(move |index| {
            if let Some(page) = weak.upgrade() {
                page.download_torrent(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_prefer_source(move || {
            if let Some(page) = weak.upgrade() {
                page.prefer_stream_source();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_extensions(move || {
            if let Some(page) = weak.upgrade() {
                page.ctx.open(Page::Marketplace(page.missing_shelf()));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_settings(move || {
            if let Some(page) = weak.upgrade() {
                page.ctx.open(Page::Settings(SettingsTab::MediaSources));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save_mapping(move || {
            if let Some(page) = weak.upgrade() {
                page.save_mapping();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_focus_episode(move |index| {
            if let Some(page) = weak.upgrade() {
                page.warm_episode(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_hover_episode(move |key| {
            if let Some(page) = weak.upgrade() {
                let episode = page.selected_episode(Some(key));

                page.warm_episode_card(episode);
            }
        });
    }

    pub(super) fn refresh_stream_context(&self, ui: &AppWindow, card: &EpisodeCard) {
        let data = ui.global::<StreamingData>();
        let unseen = ui.global::<TitleData>().get_source_unseen();
        let settings = ui.global::<SettingsData>();
        let source = self.card.borrow();
        let number = main_number(&card.reference);
        let last = if number > 0 {
            self.episode_view()
                .snapshot()
                .iter()
                .filter(|item| item.title_key == card.title_key)
                .map(|item| main_number(&item.reference))
                .max()
                .unwrap_or(number)
        } else {
            0
        };

        data.set_episode_number(number);
        data.set_episode_count(last);

        // Do not request protected artwork, or retain an old URL that would let
        // a late image callback overwrite the newly-selected episode.
        let mut preview = card.clone();

        if unseen && settings.get_hide_spoiler_thumbnails() {
            preview.thumbnail = None;
        }

        let episode = self.ctx.cards.aired(&preview, &source.title);
        let label = crate::cards::episode_label(&card.reference);
        let details = if number == 0 || source.episode_count == 0 {
            label.clone()
        } else {
            format!("{label} / {}", source.episode_count)
        };

        data.set_episode_caption(details.into());
        data.set_episode_name(
            if (unseen && settings.get_hide_spoiler_titles())
                || card.title.eq_ignore_ascii_case(&label)
            {
                "".into()
            } else {
                episode.title
            },
        );
        data.set_episode_length(episode.length);
        data.set_episode_image_url(episode.thumbnail_url);
        data.set_episode_image(episode.thumbnail);
    }

    fn switch_episode(self: &Rc<Self>, number: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if !ui.global::<TitleData>().get_source_drawer()
            || !data.get_available()
            || !self.current_source()
            || data.get_episode_number() == 0
            || number == data.get_episode_number()
        {
            return;
        }
        // Never mutate just the displayed number. The same catalogue record
        // drives search, playback, progress tracking, and file selection.
        let Some(card) = self
            .episode_view()
            .snapshot()
            .iter()
            .find(|card| {
                number > 0
                    && card.title_key == self.key
                    && main_number(&card.reference) == number
                    && (!data.get_local_only() || !self.ctx.app.episode_copies(card).is_empty())
            })
            .cloned()
        else {
            data.set_message("That episode isn’t in this season.".into());
            return;
        };

        self.cancel_stream_task();
        self.replace_source_episode(card);
        self.streaming.files.borrow_mut().take();
        data.set_mapping_open(false);
        data.set_file_picker(false);
        data.set_busy(false);
        data.set_message("".into());
        if data.get_needs_provider()
            || data.get_needs_account()
            || self.streaming.provider_unavailable.get()
        {
            self.stream_tab(data.get_tab());
        } else {
            self.refresh_streams(Search::Open);
        }
    }

    pub(super) fn open_stream_options(self: &Rc<Self>, requested: Option<StreamingSource>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let Some(card) = self.source_episode.borrow().clone() else {
            return;
        };
        let retry = self.streaming.retry.borrow_mut().take().filter(|retry| {
            Some(retry.source) == requested
                && retry.episode == card.reference
                && self.source_owner.borrow().as_ref() == Some(&retry.owner)
        });
        let streamable = self.card.borrow().kind != akaru_app::TitleKind::Manga
            && StreamingEpisode::from_catalog(&self.card.borrow().title, &card).is_ok();
        let has_copies = !self.source_copies.borrow().is_empty();

        let local_only = !streamable
            && has_copies
            && !card
                .availability
                .iter()
                .any(|copy| matches!(copy, Availability::ServerItem { .. }));

        data.set_local_only(local_only);
        data.set_available(streamable || local_only);
        if !streamable {
            self.stream_tab(0);
            return;
        }

        let TitleKey::AniList(id) = card.title_key else {
            return;
        };
        let app = &self.ctx.app;
        let settings = app
            .settings()
            .map(|settings| settings.streaming)
            .unwrap_or_default();

        let title = app.title_streaming_settings(id);

        data.set_dub(
            retry
                .as_ref()
                .map_or_else(|| title.dub.unwrap_or(settings.dub), |retry| retry.dub),
        );
        data.set_auto_select(!settings.manual_torrent_selection);

        let retry_providers = retry.map(|previous| {
            data.set_query(previous.query);
            data.set_release_group(previous.group);
            data.set_resolution(previous.resolution);
            data.set_title_wide(previous.wide);
            data.set_smart_search(previous.smart);
            data.set_best_releases(previous.best);
            data.set_batch_filter(previous.batch);
            data.set_release_sort(previous.sort);
            data.set_sort_descending(previous.descending);
            previous.providers
        });
        let configured = |source| {
            app.streaming_providers(source)
                .is_ok_and(|providers| !providers.is_empty())
        };
        // A saved stream preference must not block a playable local file offline.
        let preferred = requested.or(title
            .source
            .filter(|_| !has_copies || !app.is_offline_mode()));
        let choose_provider = preferred.is_none() && !has_copies;
        let online = choose_provider && configured(StreamingSource::Online);

        let torrent = choose_provider && !online && configured(StreamingSource::Torrent);
        let debrid = torrent
            && settings
                .debrid
                .is_some_and(|provider| app.has_debrid_key(provider));

        self.show_stream_tab(
            initial_tab(preferred, has_copies, online, torrent, debrid),
            retry_providers,
        );
    }

    pub(super) fn close_stream_options(&self) {
        self.cancel_stream_task();
        self.streaming.providers.borrow_mut().clear();
        self.streaming.release_notice.borrow_mut().clear();
        self.streaming.online.borrow_mut().clear();
        self.streaming.releases.borrow_mut().clear();
        self.streaming.release_order.borrow_mut().clear();
        self.streaming.files.borrow_mut().take();

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<StreamingData>();

            data.set_available(
                matches!(self.key, TitleKey::AniList(_))
                    && self.card.borrow().kind != akaru_app::TitleKind::Manga,
            );
            data.set_tab(0);
            data.set_local_only(false);
            data.set_query("".into());
            data.set_release_group("".into());
            data.set_resolution("".into());
            data.set_title_wide(false);
            data.set_smart_search(true);
            data.set_best_releases(false);
            data.set_batch_filter(0);
            data.set_release_sort(0);
            data.set_sort_descending(true);
            data.set_episode_length("".into());
            data.set_mapped_series("".into());
            data.set_episode_offset("".into());
            data.set_needs_provider(false);
            data.set_needs_account(false);
            data.set_preferred(false);
            data.set_providers(ModelRc::default());
            data.set_additional_providers(ModelRc::default());
            data.set_release_facts(ModelRc::default());
            data.set_episode_name("".into());
            data.set_episode_caption("".into());
            data.set_episode_number(0);
            data.set_episode_count(0);
            data.set_search_open(false);
            data.set_file_picker(false);
            data.set_mapping_open(false);
            data.set_busy(false);
            data.set_message("".into());
            data.set_rows(ModelRc::default());
            data.set_release_labels(ModelRc::default());
            data.set_episode_image(Default::default());
            data.set_episode_image_url("".into());
        }
    }

    pub(super) fn cancel_stream_warm(&self) {
        if let Some(task) = self.streaming.warm.borrow_mut().take() {
            task.abort();
        }
    }

    pub(super) fn has_stream_preference(&self, episode: &EpisodeCard) -> bool {
        matches!(episode.title_key, TitleKey::AniList(id) if self.ctx.app.title_streaming_settings(id).source.is_some())
    }

    pub(super) fn streaming_keys(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        let data = ui.global::<StreamingData>();
        let tab = data.get_tab();
        let key = pressed.focus_key();

        if matches!(key, Key::Escape | Key::GoBack) {
            if data.get_file_picker() {
                data.invoke_back_to_releases();
                return true;
            }
            if data.get_mapping_open() {
                ui.invoke_reclaim_keys();
                data.set_mapping_open(false);
                self.read_mapping(ui);
                return true;
            }
            return false;
        }
        if data.get_available()
            && !data.get_local_only()
            && !data.get_file_picker()
            && matches!(key, Key::Left | Key::Right)
        {
            let step = if key == Key::Left { -1 } else { 1 };

            data.invoke_select((tab + step).rem_euclid(4));
            return true;
        }
        if key != Key::Enter && self.streaming.confirm_transfer.take().is_some() {
            data.set_message(self.streaming.release_notice.borrow().as_str().into());
        }
        if tab > 0 && matches!(key, Key::Up | Key::Down | Key::Enter) {
            let count = i32::try_from(data.get_rows().row_count()).unwrap_or_default();

            if count > 0 && !data.get_busy() {
                let current = data.get_focused_result();
                match key {
                    Key::Up => data.set_focused_result((current - 1).max(0)),
                    Key::Down => data.set_focused_result((current + 1).min(count - 1)),
                    Key::Enter if !pressed.repeat => {
                        let index = current.max(0);
                        if tab == 3
                            && !data.get_cached_debrid()
                            && self.streaming.confirm_transfer.take() != Some(index)
                        {
                            self.streaming.confirm_transfer.set(Some(index));
                            data.set_focused_result(index);
                            data.set_message("Press Enter again to add this release to your debrid account and play it.".into());
                        } else {
                            data.invoke_choose(index, false);
                        }
                    }
                    _ => {}
                }
            }
            return true;
        }
        false
    }

    fn warm_episode(&self, index: i32) {
        let episode = usize::try_from(index)
            .ok()
            .and_then(|index| self.episode_cards().into_iter().nth(index));

        self.warm_episode_card(episode);
    }

    fn warm_episode_card(&self, episode: Option<EpisodeCard>) {
        self.cancel_stream_warm();
        if self.ctx.offline.get() || self.source_episode.borrow().is_some() {
            return;
        }

        let Some(episode) = episode else {
            return;
        };
        let TitleKey::AniList(id) = episode.title_key else {
            return;
        };
        // Hover alone must not fan out a search to unrelated providers.
        let app = self.ctx.app.clone();
        let title = app.title_streaming_settings(id);
        let Some(source) = title.source else { return };
        let query = OnlineQuery {
            provider: Some(title.online_provider).filter(|id| !id.is_empty()),
            dub: title.dub,
        };

        if source == StreamingSource::Online && query.provider.is_none() {
            return;
        }

        let Some(owner) = app.active_profile().map(|profile| profile.id) else {
            return;
        };
        let series = self.card.borrow().title.clone();

        let task = self.ctx.spawn(
            async move {
                tokio::time::sleep(Duration::from_millis(160)).await;
                if !app
                    .active_profile()
                    .is_some_and(|profile| profile.id == owner)
                {
                    return;
                }

                let Ok(episode) = app.streaming_episode(&series, &episode) else {
                    return;
                };
                if source == StreamingSource::Online {
                    let _ = app.online_streams(&episode, query).await;
                } else {
                    app.warm_stream(&episode, source).await;
                }
            },
            |()| {},
        );

        *self.streaming.warm.borrow_mut() = Some(task);
    }

    fn stream_tab(self: &Rc<Self>, tab: i32) {
        self.show_stream_tab(tab, None);
    }

    fn show_stream_tab(self: &Rc<Self>, tab: i32, retry: Option<Vec<String>>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if !(0..=3).contains(&tab)
            || !self.current_source()
            || (tab != 0 && (!data.get_available() || data.get_local_only()))
        {
            return;
        }
        self.cancel_stream_task();
        if ui.global::<TitleData>().get_source_drawer() {
            ui.invoke_reclaim_keys();
        }
        self.streaming.provider_unavailable.set(false);
        self.streaming.debrid_connected.set(false);
        self.streaming.online.borrow_mut().clear();
        self.streaming.files.borrow_mut().take();
        self.streaming.releases.borrow_mut().clear();
        self.streaming.release_order.borrow_mut().clear();
        self.streaming.release_notice.borrow_mut().clear();
        self.streaming.saved_providers.borrow_mut().clear();
        self.streaming.providers.borrow_mut().clear();
        data.set_focused_result(-1);
        data.set_tab(tab);
        data.set_rows(ModelRc::default());
        data.set_release_labels(ModelRc::default());
        data.set_release_facts(ModelRc::default());
        data.set_search_open(tab != 0);
        data.set_file_picker(false);
        data.set_mapping_open(false);
        data.set_busy(false);
        data.set_needs_provider(false);
        data.set_needs_account(false);
        data.set_cached_debrid(false);
        data.set_message("".into());
        data.set_provider_index(0);
        data.set_providers(ModelRc::default());
        data.set_additional_providers(ModelRc::default());
        data.set_search_across(false);
        data.set_preferred(false);

        let Some(source) = source(tab) else { return };
        let TitleKey::AniList(id) = self.key else {
            return;
        };
        let app = &self.ctx.app;

        let providers = match app.streaming_providers(source) {
            Ok(providers) => providers,
            Err(error) => {
                self.show_stream_error(error);
                return;
            }
        };
        let settings = app
            .settings()
            .map(|settings| settings.streaming)
            .unwrap_or_default();
        let title = app.title_streaming_settings(id);
        let online = source == StreamingSource::Online;

        let connected = !online
            && settings
                .debrid
                .is_some_and(|provider| app.has_debrid_key(provider));

        self.streaming.debrid_connected.set(connected);
        data.set_cached_debrid(
            connected
                && matches!(
                    settings.debrid,
                    Some(akaru_app::DebridProvider::TorBox | akaru_app::DebridProvider::Premiumize)
                ),
        );
        data.set_needs_provider(providers.is_empty());
        data.set_needs_account(source == StreamingSource::Debrid && !connected);
        data.set_preferred(title.source == Some(source));

        if data.get_needs_provider() {
            data.set_message(
                match source {
                    StreamingSource::Online => "Add an online streaming provider in Extensions.",
                    StreamingSource::Torrent => "Add a torrent provider in Extensions.",
                    StreamingSource::Debrid if !connected => {
                        "Add a torrent provider and connect a debrid account."
                    }
                    StreamingSource::Debrid => {
                        "Add a torrent provider to find releases for your debrid account."
                    }
                }
                .into(),
            );
            return;
        }
        if data.get_needs_account() {
            data.set_message("Connect a debrid account to play or download releases.".into());
            return;
        }

        let pins = if online {
            Vec::new()
        } else {
            match app.title_torrent_providers(id) {
                Ok(pins) => pins,
                Err(error) => {
                    self.show_stream_error(error);
                    return;
                }
            }
        };
        let chosen = retry.as_ref().unwrap_or(&pins);
        let preferred = if let Some(primary) = chosen.first() {
            primary
        } else if online {
            if title.online_provider.is_empty() {
                &settings.online_provider
            } else {
                &title.online_provider
            }
        } else {
            &settings.torrent_provider
        };
        let selected = providers
            .iter()
            .position(|provider| &provider.id == preferred);
        let names = online
            .then(|| SharedString::from("All providers"))
            .into_iter()
            .chain(
                providers
                    .iter()
                    .map(|provider| SharedString::from(provider.name.as_str())),
            )
            .collect::<Vec<_>>();
        let extra = providers
            .iter()
            .map(|provider| chosen.len() <= 1 || chosen.contains(&provider.id))
            .collect::<Vec<_>>();

        data.set_providers(ModelRc::new(VecModel::from(names)));
        data.set_provider_index(
            i32::try_from(selected.unwrap_or(0) + usize::from(online)).unwrap_or_default(),
        );
        data.set_additional_providers(ModelRc::new(VecModel::from(extra)));
        data.set_search_across(!online && chosen.len() > 1);
        *self.streaming.providers.borrow_mut() = providers;
        if !online && title.source == Some(source) {
            *self.streaming.saved_providers.borrow_mut() = pins.clone();
        }
        if online {
            self.read_mapping(&ui);
        }
        // An unavailable saved provider is not consent to silently contact a
        // different one. Leave the suggested selection for an explicit retry.
        if !preferred.is_empty() && selected.is_none() {
            self.streaming.provider_unavailable.set(true);
            data.set_message(
                "Your saved provider isn’t available. Choose another, or try the one shown.".into(),
            );
            data.set_preferred(false);
            return;
        }
        self.refresh_streams(Search::Open);
    }

    fn refresh_streams(self: &Rc<Self>, mode: Search) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if !self.current_source()
            || self.streaming.provider_unavailable.get()
            || data.get_tab() == 0
            || data.get_file_picker()
            || data.get_needs_provider()
            || data.get_needs_account()
        {
            return;
        }
        if self.streaming.providers.borrow().is_empty() {
            self.stream_tab(data.get_tab());
            return;
        }
        if self.ctx.offline.get() || self.ctx.app.is_offline_mode() {
            self.show_stream_error(StreamingError::Offline);
            return;
        }
        if data.get_tab() == 1 {
            self.load_online();
        } else {
            self.search_torrents(mode);
        }
    }

    fn provider_selection(&self, data: &StreamingData<'_>) -> Option<String> {
        let index = provider_index(data.get_tab(), data.get_provider_index())?;
        self.streaming
            .providers
            .borrow()
            .get(index)
            .map(|provider| provider.id.clone())
    }

    fn torrent_providers(&self, data: &StreamingData<'_>) -> Vec<String> {
        let Some(primary) = self.provider_selection(data) else {
            return Vec::new();
        };
        let mut ids = vec![primary];

        if data.get_search_across() {
            let checked = data.get_additional_providers();
            for (index, provider) in self.streaming.providers.borrow().iter().enumerate() {
                if provider.id != ids[0] && checked.row_data(index) == Some(true) {
                    ids.push(provider.id.clone());
                }
            }
        }
        ids
    }

    fn source_request(&self) -> Option<(EpisodeCard, StreamingEpisode, String)> {
        if !self.current_source() {
            return None;
        }

        let episode = self.source_episode.borrow().clone()?;
        let series = self.card.borrow().title.clone();

        let request = self.ctx.app.streaming_episode(&series, &episode).ok()?;

        Some((episode, request, series))
    }

    fn read_mapping(&self, ui: &AppWindow) {
        let data = ui.global::<StreamingData>();
        let TitleKey::AniList(id) = self.key else {
            return;
        };
        let provider = self.provider_selection(&data);
        let title = self.ctx.app.title_streaming_settings(id);

        let found = title.mappings.into_iter().find(|mapping| {
            Some(mapping.provider.as_str()) == provider.as_deref() && mapping.dub == data.get_dub()
        });

        if let Some(mapping) = found {
            data.set_mapped_series(mapping.series_id.into());
            data.set_episode_offset(mapping.episode_offset.to_string().into());
        } else {
            data.set_mapped_series("".into());
            data.set_episode_offset("".into());
        }
    }

    fn save_mapping(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if data.get_tab() != 1 || data.get_busy() {
            return;
        }

        let Some(provider) = self.provider_selection(&data) else {
            return;
        };
        let TitleKey::AniList(id) = self.key else {
            return;
        };
        let offset = data.get_episode_offset();
        let series_id = data.get_mapped_series().trim().to_owned();
        let dub = data.get_dub();
        let parsed = if offset.trim().is_empty() {
            Ok(0)
        } else {
            offset.trim().parse::<i32>()
        };
        let Ok(episode_offset) = parsed else {
            data.set_message("Enter a whole number for the episode offset.".into());
            return;
        };
        let app = self.ctx.app.clone();

        data.set_busy(true);

        self.run_source_task(
            async move {
                app.update_title_streaming(id, move |settings| {
                    settings
                        .mappings
                        .retain(|entry| entry.provider != provider || entry.dub != dub);

                    if !series_id.is_empty() || episode_offset != 0 {
                        settings.mappings.push(StreamingEpisodeMapping {
                            provider,
                            dub,
                            series_id,
                            episode_offset,
                        });
                    }
                })
                .await
            },
            move |page, result| {
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                match result {
                    Ok(()) => {
                        data.set_mapping_open(false);
                        ui.invoke_reclaim_keys();
                        page.load_online();
                    }
                    Err(error) => page.show_stream_error(error),
                }
            },
        );
    }

    fn load_online(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some((_, episode, _)) = self.source_request() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();
        let query = OnlineQuery {
            provider: self.provider_selection(&data),
            dub: Some(data.get_dub()),
        };

        self.start_stream_task(&data, "Finding streams…");
        self.streaming.online.borrow_mut().clear();

        self.run_source_task(
            async move { app.online_streams(&episode, query).await },
            move |page, result| match result {
                Ok(streams) => {
                    let rows = streams
                        .iter()
                        .map(|stream| StreamRow {
                            title: format!("{} · {}", stream.provider.name, stream.server).into(),
                            detail: if stream.quality.is_empty() {
                                "Automatic quality".into()
                            } else {
                                stream.quality.as_str().into()
                            },
                            action: "Play".into(),
                            secondary: "Play and use first".into(),
                            download: "".into(),
                            ..Default::default()
                        })
                        .collect();

                    let message = if streams.is_empty() {
                        "Nothing found. Try another provider or language."
                    } else {
                        ""
                    };

                    *page.streaming.online.borrow_mut() = streams;
                    page.show_stream_rows(rows, message);
                }
                Err(error) => page.show_stream_error(error),
            },
        );
    }

    fn search_torrents(self: &Rc<Self>, mode: Search) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some((_, episode, _)) = self.source_request() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();
        let providers = self.torrent_providers(&data);
        let Some((primary, additional)) = providers.split_first() else {
            self.show_stream_error(StreamingError::NoTorrentProviders);
            return;
        };
        let saved = self.streaming.saved_providers.borrow();

        data.set_preferred(!saved.is_empty() && *saved == providers);

        let query = TorrentQuery {
            provider: Some(primary.clone()),
            additional_providers: additional.to_vec(),
            smart_search: data.get_smart_search() && !data.get_title_wide(),
            best_only: data.get_best_releases(),
            query: data.get_query().into(),
            resolution: data.get_resolution().into(),
            release_group: data.get_release_group().into(),
            title_wide: data.get_title_wide(),
            batch: match data.get_batch_filter() {
                1 => BatchFilter::Episodes,
                2 => BatchFilter::Batches,
                _ => BatchFilter::Any,
            },
        };

        data.set_file_picker(false);
        self.start_stream_task(&data, "Searching for releases…");
        self.streaming.releases.borrow_mut().clear();
        self.streaming.release_order.borrow_mut().clear();
        self.streaming.release_notice.borrow_mut().clear();
        self.streaming.files.borrow_mut().take();

        let owner = self.source_owner.borrow().clone();

        self.run_source_task(
            async move {
                if mode == Search::Refine {
                    tokio::time::sleep(REFINE_DELAY).await;
                    if app.active_profile().map(|profile| profile.id) != owner {
                        return Err(StreamingError::ProfileChanged);
                    }
                }
                if mode == Search::Refresh {
                    app.refresh_torrent_releases(&episode, query).await
                } else {
                    app.browse_torrent_releases(&episode, query).await
                }
            },
            move |page, result| {
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                match result {
                    Ok(result) => {
                        *page.streaming.release_notice.borrow_mut() = result.notice();
                        *page.streaming.releases.borrow_mut() = result.releases;
                        page.publish_releases(&data);
                    }
                    Err(error) => page.show_stream_error(error),
                }
            },
        );
    }

    fn publish_releases(&self, data: &StreamingData<'_>) {
        let releases = self.streaming.releases.borrow();
        // Keep the complete backing results. Sorting precedes the UI cap and a
        // visible index always maps to the original provider/release object.
        let mut order = TorrentRelease::sorted_indices(
            &releases,
            release_sort(data.get_release_sort()),
            !data.get_sort_descending(),
        );

        order.truncate(RELEASE_LIMIT);

        let debrid = data.get_tab() == 3;

        self.streaming.confirm_transfer.set(None);

        let connected = self.streaming.debrid_connected.get();
        let rows = order
            .iter()
            .map(|&index| {
                let mut row = release_row(
                    &releases[index].name,
                    debrid,
                    connected,
                    data.get_cached_debrid(),
                );

                row.release_id = releases[index].download_id().into();
                row
            })
            .collect();
        let labels: Vec<SharedString> = order
            .iter()
            .map(|&index| release_label(&releases[index]).into())
            .collect();
        let facts: Vec<_> = order
            .iter()
            .map(|&index| release_facts(&releases[index]))
            .collect();
        let mut message = self.streaming.release_notice.borrow().clone();

        if releases.len() > RELEASE_LIMIT {
            message = format!("Showing {RELEASE_LIMIT} of {}. {message}", releases.len())
                .trim_end()
                .to_owned();
        }
        *self.streaming.release_order.borrow_mut() = order;
        data.set_release_labels(ModelRc::new(VecModel::from(labels)));
        data.set_release_facts(ModelRc::new(VecModel::from(facts)));
        self.show_stream_rows(rows, &message);
    }

    fn release_at(&self, visible_index: usize) -> Option<TorrentRelease> {
        let index = *self.streaming.release_order.borrow().get(visible_index)?;
        let release = self.streaming.releases.borrow().get(index).cloned()?;
        let (_, episode, _) = self.source_request()?;

        if let Err(error) = release.check_episode(episode.number) {
            self.show_stream_error(error);
            return None;
        }
        Some(release)
    }

    fn play_best_match(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let debrid = data.get_tab() == 3;

        if data.get_busy()
            || data.get_file_picker()
            || data.get_needs_account()
            || data.get_needs_provider()
            || !(debrid && data.get_cached_debrid()
                || data.get_tab() == 2 && data.get_auto_select())
        {
            return;
        }

        let Some((_, episode, _)) = self.source_request() else {
            return;
        };
        // Use the active, explicitly filtered results, not a second default
        // lookup that could broaden the user's chosen providers.
        let release = {
            let releases = self.streaming.releases.borrow();
            self.streaming
                .release_order
                .borrow()
                .iter()
                .filter_map(|index| releases.get(*index))
                .find(|release| release.automatic_candidate(&episode, debrid))
                .cloned()
        };
        let Some(release) = release else {
            data.set_message("No clear match for this episode. Choose a release yourself.".into());
            return;
        };

        self.open_stream_player(if debrid {
            StreamSelection::Debrid {
                release,
                allow_uncached: false,
            }
        } else {
            StreamSelection::Torrent {
                release,
                file: None,
            }
        });
    }

    fn choose_stream(self: &Rc<Self>, index: i32, secondary: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if data.get_busy()
            || index >= data.get_rows().row_count()
            || !ui.global::<TitleData>().get_source_drawer()
            || data.get_tab() == 0
        {
            return;
        }
        if data.get_tab() == 1 {
            let stream = self.streaming.online.borrow().get(index).cloned();

            if let Some(stream) = stream {
                self.play_online(stream, secondary);
            }
            return;
        }
        if data.get_file_picker() {
            if let Some((release, file)) = self.selected_file(index) {
                self.open_stream_player(StreamSelection::Torrent {
                    release,
                    file: Some(file),
                });
            }
            return;
        }

        let Some(release) = self.release_at(index) else {
            return;
        };

        self.streaming.confirm_transfer.set(None);
        if data.get_tab() == 3 {
            self.open_stream_player(StreamSelection::Debrid {
                release,
                allow_uncached: secondary || !data.get_cached_debrid(),
            });
        } else if secondary {
            self.download_debrid(release, index);
        } else {
            self.pick_torrent_file(release, true);
        }
    }

    fn selected_file(&self, index: usize) -> Option<(TorrentRelease, usize)> {
        let state = self.streaming.files.borrow();
        let (release, files) = state.as_ref()?;
        Some((release.clone(), files.get(index)?.index))
    }

    fn play_online(self: &Rc<Self>, stream: OnlineStream, pinned: bool) {
        if !pinned {
            self.open_stream_player(StreamSelection::Online(stream));
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let TitleKey::AniList(id) = self.key else {
            return;
        };
        let app = self.ctx.app.clone();
        let provider = stream.provider.id.clone();
        let server = stream.server.clone();
        let quality = stream.quality.clone();
        let dub = stream.dub;

        ui.global::<StreamingData>().set_busy(true);
        self.run_source_task(
            async move {
                app.update_title_streaming(id, move |settings| {
                    settings.online_provider = provider;
                    settings.online_server = server;
                    settings.online_quality = quality;
                    settings.dub = Some(dub);
                    settings.source = Some(StreamingSource::Online);
                })
                .await
            },
            move |page, result| match result {
                Ok(()) => page.open_stream_player(StreamSelection::Online(stream)),
                Err(error) => page.show_stream_error(error),
            },
        );
    }

    fn pick_torrent_file(self: &Rc<Self>, release: TorrentRelease, play_when_single: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();
        let selected = release.clone();

        ui.invoke_reclaim_keys();
        data.set_file_picker(true);
        self.start_stream_task(&data, "Loading the file list…");

        self.run_source_task(
            async move { app.torrent_files(&release).await },
            move |page, result| match result {
                Ok(files) if play_when_single && files.len() == 1 => {
                    page.open_stream_player(StreamSelection::Torrent {
                        release: selected,
                        file: files.first().map(|file| file.index),
                    });
                }
                Ok(files) => {
                    let rows = files
                        .iter()
                        .map(|file| StreamRow {
                            title: file.path.to_string_lossy().as_ref().into(),
                            detail: crate::text::size(file.bytes).into(),
                            action: "Play".into(),
                            secondary: "".into(),
                            download: "Download torrent".into(),
                            release_id: selected.download_id().into(),
                            file_index: file.index as i32,
                            transfer: Default::default(),
                        })
                        .collect();

                    *page.streaming.files.borrow_mut() = Some((selected, files));
                    page.show_stream_rows(rows, "");
                }
                Err(error) => page.show_stream_error(error),
            },
        );
    }

    fn missing_shelf(&self) -> ExtensionShelf {
        let tab = self
            .ctx
            .ui
            .upgrade()
            .map(|ui| ui.global::<StreamingData>().get_tab());

        match tab.and_then(source) {
            Some(StreamingSource::Online) => ExtensionShelf::Online,
            _ => ExtensionShelf::Torrents,
        }
    }

    fn prefer_stream_source(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let Some(source) = source(data.get_tab()) else {
            return;
        };
        let TitleKey::AniList(id) = self.key else {
            return;
        };

        if data.get_busy() || data.get_file_picker() {
            return;
        }

        let save = !data.get_preferred();
        let torrent = source != StreamingSource::Online;

        let pins = if save && torrent {
            self.torrent_providers(&data)
        } else {
            Vec::new()
        };

        if save
            && (!torrent
                || pins.is_empty()
                || data.get_needs_account()
                || data.get_needs_provider())
        {
            return;
        }

        let selected = pins.clone();
        let app = self.ctx.app.clone();
        let profile = self.source_owner.borrow().clone();

        data.set_busy(true);
        self.run_source_task(
            async move {
                if torrent {
                    app.set_title_torrent_providers(id, pins).await?;
                }
                if app.active_profile().map(|profile| profile.id) != profile {
                    return Err(StreamingError::ProfileChanged);
                }
                app.update_title_streaming(id, move |settings| {
                    settings.source = save.then_some(source);
                    if !save && !torrent {
                        settings.online_provider.clear();
                        settings.online_server.clear();
                        settings.online_quality.clear();
                        settings.dub = None;
                    }
                })
                .await
            },
            move |page, result| match result {
                Ok(()) => {
                    let Some(ui) = page.ctx.ui.upgrade() else {
                        return;
                    };
                    let data = ui.global::<StreamingData>();

                    data.set_busy(false);
                    data.set_preferred(save);
                    *page.streaming.saved_providers.borrow_mut() = selected;
                    page.ctx.toast(if save {
                        "This title will use this source first."
                    } else {
                        "This title no longer has a first source."
                    });
                }
                Err(error) => page.show_stream_error(error),
            },
        );
    }

    fn download_torrent(self: &Rc<Self>, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let Some((episode, _, series)) = self.source_request() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();

        if data.get_busy() || index >= data.get_rows().row_count() {
            return;
        }
        if data.get_tab() == 3 {
            if let Some(release) = self.release_at(index) {
                self.download_debrid(release, index);
            }
            return;
        }
        if data.get_tab() != 2 {
            return;
        }

        let selected = if data.get_file_picker() {
            self.selected_file(index)
                .map(|(release, file)| (release, Some(file)))
        } else {
            self.release_at(index).map(|release| (release, None))
        };
        let Some((release, file)) = selected else {
            return;
        };

        let rows = data.get_rows();

        mark_preparation(&rows, index, DownloadPhase::Queued);
        data.set_busy(true);
        data.set_message("Preparing the download…".into());

        let selected = release.clone();

        self.run_source_task(
            async move {
                app.download_torrent(&episode, &series, &release, file)
                    .await
            },
            move |page, result| {
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                finish_preparation(&rows, index, &result);
                data.set_busy(false);

                match result {
                    Ok(()) => data.set_message("Sent to your torrent app.".into()),
                    Err(StreamingError::FileRequired) => page.pick_torrent_file(selected, false),
                    Err(error) => page.show_stream_error(error),
                }
            },
        );
    }

    fn download_debrid(self: &Rc<Self>, release: TorrentRelease, index: usize) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some((episode, _, series)) = self.source_request() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();

        if !app.settings().is_ok_and(|settings| {
            settings
                .streaming
                .debrid
                .is_some_and(|provider| app.has_debrid_key(provider))
        }) {
            data.set_message("Connect a debrid account to download this release.".into());
            data.set_needs_account(data.get_tab() == 3);

            return;
        }

        let rows = data.get_rows();

        mark_preparation(&rows, index, DownloadPhase::Queued);
        data.set_busy(true);
        data.set_message("Waiting for your debrid service to get this release ready…".into());

        self.run_source_task(
            async move {
                app.download_torrent_from_debrid(&episode, &series, &release)
                    .await
            },
            move |page, result| {
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                finish_preparation(&rows, index, &result);
                data.set_busy(false);

                match result {
                    Ok(()) => data.set_message("Added to Downloads.".into()),
                    Err(error) => page.show_stream_error(error),
                }
            },
        );
    }

    fn open_stream_player(&self, selection: StreamSelection) {
        let Some((episode, _, series)) = self.source_request() else {
            return;
        };

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let Some(source) = source(data.get_tab()) else {
            return;
        };
        let Some(owner) = self.source_owner.borrow().clone() else {
            return;
        };

        if ui.get_route_loading() {
            return;
        }

        let retry = Retry {
            owner,
            source,
            episode: episode.reference.clone(),
            providers: match &selection {
                StreamSelection::Online(stream) => vec![stream.provider.id.clone()],
                _ => self.torrent_providers(&data),
            },
            dub: data.get_dub(),
            query: data.get_query(),
            group: data.get_release_group(),
            resolution: data.get_resolution(),
            wide: data.get_title_wide(),
            smart: data.get_smart_search(),
            best: data.get_best_releases(),
            batch: data.get_batch_filter(),
            sort: data.get_release_sort(),
            descending: data.get_sort_descending(),
        };
        let selection = StreamingPlay::new(selection, self.episode_view().snapshot());

        self.close_sources();
        *self.streaming.retry.borrow_mut() = Some(retry);
        self.ctx.open(Page::Player(PlayRequest::Streaming {
            episode: Box::new(episode),
            series,
            selection,
        }));
    }

    // Aborting a Tokio task cannot cancel a completed result that is already
    // queued for Slint. Check both the request generation and profile at the UI
    // boundary before touching state or opening a player.
    pub(super) fn run_source_task<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl std::future::Future<Output = T> + Send + 'static,
        then: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        self.cancel_stream_task();

        let generation = self.streaming.generation.get();
        let app = self.ctx.app.clone();
        let profile = self.source_owner.borrow().clone();
        let expected = profile.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move {
                if expected.is_none() || app.active_profile().map(|profile| profile.id) != expected
                {
                    return None;
                }
                Some(work.await)
            },
            move |result| {
                let Some(page) = weak.upgrade() else { return };

                if page.streaming.generation.get() != generation
                    || page.source_episode.borrow().is_none()
                {
                    return;
                }
                page.streaming.task.borrow_mut().take();
                if let Some(result) = result
                    && page.ctx.app.active_profile().map(|profile| profile.id) == profile
                {
                    then(&page, result);
                } else {
                    page.close_sources();
                }
            },
        );

        *self.streaming.task.borrow_mut() = Some(task);
    }

    fn start_stream_task(&self, data: &StreamingData<'_>, message: &str) {
        data.set_focused_result(-1);
        data.set_rows(ModelRc::default());
        data.set_release_labels(ModelRc::default());
        data.set_release_facts(ModelRc::default());
        data.set_busy(true);
        data.set_message(message.into());
    }

    pub(super) fn cancel_stream_task(&self) {
        self.streaming.confirm_transfer.set(None);
        self.streaming
            .generation
            .set(self.streaming.generation.get().wrapping_add(1));
        if let Some(task) = self.streaming.task.borrow_mut().take() {
            task.abort();
        }
    }

    fn release_status(&self, episode: &EpisodeCard, row: &StreamRow) -> crate::DownloadStatus {
        self.downloads.release(
            &self.key,
            episode,
            row.release_id.as_str(),
            usize::try_from(row.file_index).ok(),
        )
    }

    pub(super) fn refresh_release_downloads(&self, before: &Transfer, after: &Transfer) {
        let source = self.source_episode.borrow();
        let Some(episode) = source.as_ref() else {
            return;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let rows = ui.global::<StreamingData>().get_rows();

        for (index, mut row) in rows.iter().enumerate() {
            let id = Some(row.release_id.as_str());

            if !row.release_id.is_empty()
                && (before.release.as_deref() == id || after.release.as_deref() == id)
            {
                let transfer = self.release_status(episode, &row);

                if row.transfer != transfer {
                    row.transfer = transfer;
                    rows.set_row_data(index, row);
                }
            }
        }
    }

    fn show_stream_rows(&self, mut rows: Vec<StreamRow>, message: &str) {
        if let Some(episode) = self.source_episode.borrow().as_ref() {
            for row in rows.iter_mut().filter(|row| !row.release_id.is_empty()) {
                row.transfer = self.release_status(episode, row);
            }
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<StreamingData>();

            data.set_busy(false);
            data.set_message(message.into());
            data.set_rows(ModelRc::new(VecModel::from(rows)));
        }
    }

    fn show_stream_error(&self, error: StreamingError) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<StreamingData>();

            data.set_busy(false);
            data.set_message(stream_message(&error).into());
            data.set_needs_provider(matches!(
                error,
                StreamingError::NoOnlineProviders | StreamingError::NoTorrentProviders
            ));
            data.set_needs_account(
                data.get_tab() == 3 && matches!(error, StreamingError::NoDebridAccount),
            );
        }
    }
}

// Never display an extension's raw error, local path, client URL or account
// response. These strings are visible to screen readers as well as on screen.
pub(super) fn stream_message(error: &StreamingError) -> &'static str {
    use StreamingError::*;
    match error {
        NoOnlineProviders => "Add an online streaming provider in Extensions.",
        NoTorrentProviders => "Add a torrent provider in Extensions.",
        ProviderUnavailable => {
            "This provider is no longer available. Choose another in Extensions."
        }
        ProviderTimeout | TorrentMetadataTimeout(_) => {
            "This took too long. Try again or choose another release."
        }
        TitleMissing => "No matching title. Try another provider or Fix match.",
        EpisodeMissing | SourcesMissing => {
            "No streams for this episode. Try another language or provider."
        }
        EpisodeMismatch => "This release is for a different episode. Choose that episode first.",
        TorrentsMissing => "No releases found. Try fewer filters.",
        FileRequired => "Choose the file for this episode.",
        FilesMissing => "No video files were found in this release.",
        Magnet => "Akaru can’t open this release. Choose another.",
        MagnetRequiresExternalClient | TorrentClientMissing | TorrentClientUrl => {
            "Set up a torrent app in Streaming settings."
        }
        TorrentClientAuthentication => "Check the torrent app sign-in in Streaming settings.",
        TorrentClientHttp(_)
        | TorrentClientSubmission
        | TorrentClientResponse(_)
        | TransmissionSession => {
            "The torrent app didn’t accept the request. Check Streaming settings."
        }
        NoDebridAccount | Secret(_) | EmptyDebridKey | LinkExpired => {
            "Reconnect your debrid account in Settings under Media sources."
        }
        DebridSubscription => "This account needs an active debrid subscription.",
        Debrid(_) => {
            "Your debrid service couldn’t get this release ready. Choose another or try again."
        }
        Torrent(_) => "Couldn’t open this release. Choose another or try again.",
        Download(_) | CacheDirectory(_) => {
            "Couldn’t start the download. Check your free space and download settings."
        }
        ProfileChanged | Profile(_) => "The profile changed. Open the sources again.",
        Preferences(_) | Catalog(_) => "Couldn’t save this source. Try again.",
        NoAnimeMapping => "This title needs a match before it can stream. Choose Fix match.",
        Offline => "You’re offline. Choose a copy on this device in Library.",
        Network(_) => "Check your internet connection and try again.",
        Extensions(_) | Provider(_) => {
            "The provider had a problem. Try another, or check it in Extensions."
        }
    }
}

fn finish_preparation(
    rows: &ModelRc<StreamRow>,
    index: usize,
    result: &Result<(), StreamingError>,
) {
    let phase = if matches!(result, Ok(()) | Err(StreamingError::FileRequired)) {
        DownloadPhase::Idle
    } else {
        DownloadPhase::Rejected
    };

    mark_preparation(rows, index, phase);
}

fn mark_preparation(rows: &ModelRc<StreamRow>, index: usize, phase: DownloadPhase) {
    if let Some(mut row) = rows.row_data(index)
        && row.transfer.key.is_empty()
    {
        row.transfer.phase = phase;
        rows.set_row_data(index, row);
    }
}

fn source(tab: i32) -> Option<StreamingSource> {
    match tab {
        1 => Some(StreamingSource::Online),
        2 => Some(StreamingSource::Torrent),
        3 => Some(StreamingSource::Debrid),
        _ => None,
    }
}

fn release_label(release: &TorrentRelease) -> String {
    if release.batch {
        "Several episodes".to_owned()
    } else {
        release.episode.map_or_else(
            || "One episode".into(),
            |number| format!("Episode {number}"),
        )
    }
}

fn main_number(reference: &EpisodeRef) -> i32 {
    match reference {
        EpisodeRef::Main { number } => i32::try_from(*number).unwrap_or_default(),
        _ => 0,
    }
}

fn initial_tab(
    preferred: Option<StreamingSource>,
    has_copies: bool,
    online: bool,
    torrent: bool,
    debrid: bool,
) -> i32 {
    match preferred {
        Some(StreamingSource::Online) => 1,
        Some(StreamingSource::Torrent) => 2,
        Some(StreamingSource::Debrid) => 3,
        None if has_copies => 0,
        None if online || !torrent => 1,
        None if debrid => 3,
        None => 2,
    }
}

fn provider_index(tab: i32, index: i32) -> Option<usize> {
    let index = usize::try_from(index).ok()?;
    match tab {
        1 => index.checked_sub(1), // Online alone includes “All providers”.
        2 | 3 => Some(index),
        _ => None,
    }
}

fn release_sort(index: i32) -> TorrentSort {
    match index {
        1 => TorrentSort::Seeders,
        2 => TorrentSort::Resolution,
        3 => TorrentSort::Size,
        4 => TorrentSort::Date,
        _ => TorrentSort::Recommended,
    }
}

fn seeder_label(seeders: i64) -> String {
    match seeders {
        ..0 => String::new(),
        0 => "No seeders".into(),
        1 => "1 seeder".into(),
        _ => format!("{seeders} seeders"),
    }
}

fn release_facts(release: &TorrentRelease) -> ReleaseFacts {
    ReleaseFacts {
        resolution: release.resolution.as_str().into(),
        group: release.release_group.as_str().into(),
        codec: release.codec.as_str().into(),
        audio: release.audio.as_str().into(),
        subtitles: release.subtitles.as_str().into(),
        size: release.size.as_str().into(),
        date: release.date.as_str().into(),
        provider: release.provider.name.as_str().into(),
        seeders: seeder_label(release.seeders).into(),
        batch: release.batch,
        best: release.best_release,
        confirmed: release.confirmed,
    }
}

fn release_row(name: &str, debrid: bool, connected: bool, can_check: bool) -> StreamRow {
    let (action, secondary, download) = if debrid {
        if can_check {
            ("Check and play", "Add and play", "Download with debrid")
        } else {
            ("Add and play", "", "Download with debrid")
        }
    } else {
        (
            "Play",
            if connected {
                "Download with debrid"
            } else {
                ""
            },
            "Download torrent",
        )
    };
    StreamRow {
        title: name.into(),
        detail: "".into(),
        action: action.into(),
        secondary: secondary.into(),
        download: download.into(),
        file_index: -1,
        ..Default::default()
    }
}

#[cfg(test)]
mod selector_tests {
    use super::*;

    #[test]
    fn initial_selection_does_not_skip_library_or_repurpose_saved_sources() {
        assert_eq!(initial_tab(None, true, true, true, true), 0);
        assert_eq!(initial_tab(None, false, false, false, false), 1);
        assert_eq!(initial_tab(None, false, true, true, true), 1);
        assert_eq!(initial_tab(None, false, false, true, false), 2);
        assert_eq!(initial_tab(None, false, false, true, true), 3);
        for saved in [
            StreamingSource::Online,
            StreamingSource::Torrent,
            StreamingSource::Debrid,
        ] {
            let tab = initial_tab(Some(saved), true, false, false, false);

            assert_eq!(source(tab), Some(saved));
        }
    }

    #[test]
    fn real_provider_indices_do_not_fan_out_to_all_torrent_extensions() {
        assert_eq!(provider_index(0, 0), None);
        assert_eq!(provider_index(1, 0), None);
        assert_eq!(provider_index(1, 1), Some(0));
        for tab in [2, 3] {
            assert_eq!(provider_index(tab, -1), None);
            assert_eq!(provider_index(tab, 0), Some(0));
            assert_eq!(provider_index(tab, 2), Some(2));
        }
    }

    #[test]
    fn release_actions_distinguish_new_transfers_from_availability_checks() {
        let local = release_row("a", false, false, false);

        assert!(local.secondary.is_empty());
        assert_eq!(local.download, "Download torrent");

        let p2p = release_row("b", false, true, true);

        assert_eq!(p2p.secondary, "Download with debrid");

        let checked = release_row("c", true, true, true);

        assert_eq!(checked.action, "Check and play");
        assert_eq!(checked.secondary, "Add and play");
        assert_eq!(checked.download, "Download with debrid");

        let direct = release_row("d", true, true, false);

        assert_eq!(direct.action, "Add and play");
        assert!(direct.secondary.is_empty());
    }

    #[test]
    fn provider_errors_are_actionable_without_leaking_paths_or_response_text() {
        let path = StreamingError::CacheDirectory(std::io::Error::other("/private/fixture/token"));

        assert!(!stream_message(&path).contains("fixture"));
        assert!(stream_message(&StreamingError::Offline).contains("Library"));
        assert!(stream_message(&StreamingError::EpisodeMismatch).contains("different episode"));
    }

    #[test]
    fn selector_keys_cover_all_sort_modes_and_missing_metadata() {
        assert_eq!(release_sort(0), TorrentSort::Recommended);
        assert_eq!(release_sort(1), TorrentSort::Seeders);
        assert_eq!(release_sort(2), TorrentSort::Resolution);
        assert_eq!(release_sort(3), TorrentSort::Size);
        assert_eq!(release_sort(4), TorrentSort::Date);
        assert_eq!(seeder_label(-1), "");
        assert_eq!(seeder_label(0), "No seeders");
        assert_eq!(seeder_label(1), "1 seeder");
        assert_eq!(seeder_label(50), "50 seeders");
        assert_eq!(main_number(&EpisodeRef::Movie), 0);
        assert_eq!(main_number(&EpisodeRef::Main { number: 42 }), 42);
    }
}
