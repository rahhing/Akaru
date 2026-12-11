use std::{cell::RefCell, cmp::Reverse, rc::Rc, sync::Arc, time::Duration};

use akaru_app::{
    EpisodeCard, SettingsTab, TitleKey,
    streaming::{
        BatchFilter, OnlineQuery, OnlineStream, StreamSelection, StreamingEpisode,
        StreamingEpisodeMapping, StreamingError, StreamingProvider, StreamingSource, TorrentFile,
        TorrentQuery, TorrentRelease,
    },
};
use akaru_focus::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, StreamRow, StreamingData,
    keys::Pressed,
    navigation::{Page, PlayRequest, StreamingPlay},
    pages::title::TitleController,
};

#[derive(Default)]
pub(super) struct State {
    providers: RefCell<Vec<StreamingProvider>>,
    online: RefCell<Vec<OnlineStream>>,
    releases: RefCell<Vec<TorrentRelease>>,
    release_order: RefCell<Vec<usize>>,
    files: RefCell<Option<(TorrentRelease, Vec<TorrentFile>)>>,
    task: RefCell<Option<tokio::task::AbortHandle>>,
    warm: RefCell<Option<tokio::task::AbortHandle>>,
}

impl TitleController {
    pub(super) fn connect_streaming(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<StreamingData>();
        let weak = Rc::downgrade(self);

        data.set_available(
            matches!(self.key, TitleKey::AniList(_))
                && self.card.borrow().kind != akaru_app::TitleKind::Manga,
        );
        data.on_select(move |tab| {
            if let Some(page) = weak.upgrade() {
                page.stream_tab(tab);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_provider(move |index| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();

            data.set_provider_index(index);
            if data.get_tab() == 1 {
                page.read_mapping(&ui);
                page.load_online();
            } else {
                page.search_torrents();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_language(move |dub| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };

            ui.global::<StreamingData>().set_dub(dub);
            page.read_mapping(&ui);
            page.load_online();
        });

        let weak = Rc::downgrade(self);

        data.on_auto_select_play(move || {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };

            if let Some(source) = source(ui.global::<StreamingData>().get_tab()) {
                page.open_stream_player(StreamSelection::Automatic(source));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search(move || {
            if let Some(page) = weak.upgrade() {
                page.search_torrents();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_sort_releases(move |sort| {
            let Some(page) = weak.upgrade() else { return };
            let Some(ui) = page.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<StreamingData>();
            if !data.get_busy() && !data.get_file_picker() && data.get_tab() > 1 {
                data.set_release_sort(sort.clamp(0, 2));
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
            page.cancel_stream_task();
            page.streaming.files.borrow_mut().take();
            data.set_file_picker(false);
            data.set_focused_result(-1);
            page.publish_releases(&data);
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
                page.ctx
                    .open(Page::Extensions(akaru_app::ExtensionsTab::Marketplace));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_settings(move || {
            if let Some(page) = weak.upgrade() {
                page.ctx.open(Page::Settings(SettingsTab::OnlineStreaming));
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

    pub(super) fn open_stream_options(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let Some(card) = self.source_episode.borrow().clone() else {
            return;
        };
        let settings = self
            .ctx
            .app
            .settings()
            .map(|settings| settings.streaming)
            .unwrap_or_default();
        let TitleKey::AniList(id) = card.title_key else {
            data.set_available(false);
            return;
        };
        let title = self.ctx.app.title_streaming_settings(id);

        data.set_available(
            StreamingEpisode::from_catalog(&self.card.borrow().title, &card).is_ok(),
        );
        let source = self.card.borrow();
        let episode = self.ctx.cards.aired(&card, &source.title);
        let label = crate::cards::episode_label(&card.reference);
        let details = if card.reference == akaru_app::EpisodeRef::Movie || source.episode_count == 0
        {
            label.clone()
        } else {
            format!("{label} / {}", source.episode_count)
        };
        data.set_episode_caption(details.into());
        data.set_episode_name(if card.title.eq_ignore_ascii_case(&label) {
            "".into()
        } else {
            episode.title
        });
        data.set_episode_length(episode.length);
        data.set_episode_image_url(episode.thumbnail_url);
        data.set_episode_image(episode.thumbnail);

        data.set_dub(title.dub.unwrap_or(settings.dub));
        data.set_auto_select(!settings.manual_torrent_selection);
        data.set_query("".into());
        data.set_release_group("".into());
        data.set_resolution("".into());
        data.set_title_wide(false);
        data.set_batch_filter(0);
        data.set_release_sort(0);
        data.set_tab(0);
    }

    pub(super) fn close_stream_options(&self) {
        self.cancel_stream_task();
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

    pub(super) fn play_default_stream(self: &Rc<Self>, episode: EpisodeCard) {
        let TitleKey::AniList(id) = episode.title_key else {
            return;
        };
        let preferred = self.ctx.app.title_streaming_settings(id).source;

        if let Some(source) = preferred {
            if source == StreamingSource::Torrent
                && self
                    .ctx
                    .app
                    .settings()
                    .is_ok_and(|settings| settings.streaming.manual_torrent_selection)
            {
                self.stream_tab(2);
            } else if source == StreamingSource::Debrid && !self.has_cached_debrid() {
                self.stream_tab(3);
            } else {
                self.open_stream_player(StreamSelection::Automatic(source));
            }

            return;
        }

        let torrent = self
            .ctx
            .app
            .streaming_providers(StreamingSource::Torrent)
            .is_ok_and(|providers| !providers.is_empty());
        let online = self
            .ctx
            .app
            .streaming_providers(StreamingSource::Online)
            .is_ok_and(|providers| !providers.is_empty());
        let manual = self
            .ctx
            .app
            .settings()
            .is_ok_and(|settings| settings.streaming.manual_torrent_selection);
        let debrid = self
            .ctx
            .app
            .settings()
            .is_ok_and(|settings| settings.streaming.debrid.is_some());

        if online || (torrent && !manual && debrid && self.has_cached_debrid()) {
            self.open_stream_player(StreamSelection::Default);
        } else if torrent {
            self.stream_tab(2);

            if manual {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    ui.global::<StreamingData>().set_search_open(true);
                    self.search_torrents();
                }
            } else {
                self.open_stream_player(StreamSelection::Automatic(StreamingSource::Torrent));
            }
        } else {
            self.stream_tab(1);
        }
    }

    pub(super) fn streaming_keys(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        let data = ui.global::<StreamingData>();
        let tab = data.get_tab();

        if data.get_search_open() && matches!(pressed.focus_key(), Key::Escape | Key::GoBack) {
            data.set_search_open(false);

            return true;
        }

        if data.get_available() && !data.get_search_open() {
            match pressed.focus_key() {
                Key::Left | Key::Right => {
                    let step = if pressed.focus_key() == Key::Left {
                        -1
                    } else {
                        1
                    };

                    data.invoke_select((tab + step).rem_euclid(4));

                    return true;
                }
                _ => {}
            }
        }

        if tab > 0 {
            match pressed.focus_key() {
                Key::Up => data.set_focused_result((data.get_focused_result() - 1).max(0)),
                Key::Down => {
                    let last = i32::try_from(data.get_rows().row_count())
                        .unwrap_or_default()
                        .saturating_sub(1);

                    data.set_focused_result((data.get_focused_result() + 1).min(last));
                }
                Key::Enter if !data.get_busy() => {
                    data.invoke_choose(data.get_focused_result().max(0), false)
                }
                _ => return false,
            }

            return true;
        }

        false
    }

    fn has_cached_debrid(&self) -> bool {
        self.ctx.app.settings().is_ok_and(|settings| {
            matches!(
                settings.streaming.debrid,
                Some(akaru_app::DebridProvider::TorBox | akaru_app::DebridProvider::Premiumize)
            )
        })
    }

    fn warm_episode(&self, index: i32) {
        let episode = usize::try_from(index)
            .ok()
            .and_then(|index| self.episode_cards().into_iter().nth(index));

        self.warm_episode_card(episode);
    }

    fn warm_episode_card(&self, episode: Option<EpisodeCard>) {
        self.cancel_stream_warm();

        let Some(episode) = episode else {
            return;
        };
        let TitleKey::AniList(id) = episode.title_key else {
            return;
        };
        let Ok(episode) = self
            .ctx
            .app
            .streaming_episode(&self.card.borrow().title, &episode)
        else {
            return;
        };
        let app = self.ctx.app.clone();

        let source = app
            .title_streaming_settings(id)
            .source
            .unwrap_or(StreamingSource::Online);

        if !app
            .streaming_providers(source)
            .is_ok_and(|providers| !providers.is_empty())
        {
            return;
        }

        let task = self.ctx.spawn(
            async move {
                tokio::time::sleep(Duration::from_millis(160)).await;
                app.warm_stream(&episode, source).await;
            },
            |()| {},
        );

        *self.streaming.warm.borrow_mut() = Some(task);
    }

    fn stream_tab(self: &Rc<Self>, tab: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();

        self.cancel_stream_task();
        data.set_focused_result(-1);
        data.set_tab(tab);
        data.set_rows(ModelRc::default());
        data.set_search_open(false);
        data.set_file_picker(false);
        data.set_mapping_open(false);
        data.set_busy(false);
        data.set_needs_provider(false);
        data.set_needs_account(false);
        data.set_cached_debrid(self.has_cached_debrid());
        data.set_message("".into());
        data.set_provider_index(0);

        let Some(source) = source(tab) else { return };
        let providers = self.ctx.app.streaming_providers(source).unwrap_or_default();
        let settings = self
            .ctx
            .app
            .settings()
            .map(|settings| settings.streaming)
            .unwrap_or_default();

        if providers.is_empty() {
            data.set_needs_provider(true);
            data.set_message(
                match source {
                    StreamingSource::Online => {
                        "Install an online streaming provider to find episodes."
                    }
                    StreamingSource::Torrent => {
                        "Install a torrent provider to search for releases."
                    }
                    StreamingSource::Debrid => {
                        "Install a torrent provider to find releases for your debrid account."
                    }
                }
                .into(),
            );
        }

        if source == StreamingSource::Debrid
            && !settings
                .debrid
                .is_some_and(|provider| self.ctx.app.has_debrid_key(provider))
        {
            data.set_needs_account(true);

            if !data.get_needs_provider() {
                data.set_message("Connect a debrid account to play or download releases.".into());
            }
        }

        let preferred = match (&self.key, source) {
            (TitleKey::AniList(id), StreamingSource::Online) => {
                self.ctx.app.title_streaming_settings(*id).online_provider
            }
            _ => String::new(),
        };
        let selected = providers
            .iter()
            .position(|provider| provider.id == preferred);
        let all_label = if source == StreamingSource::Online {
            "All providers"
        } else {
            "Across providers"
        };
        let names = std::iter::once(SharedString::from(all_label))
            .chain(
                providers
                    .iter()
                    .map(|provider| provider.name.as_str().into()),
            )
            .collect::<Vec<_>>();

        data.set_providers(ModelRc::new(VecModel::from(names)));
        data.set_provider_index(
            selected
                .and_then(|index| i32::try_from(index + 1).ok())
                .unwrap_or_default(),
        );
        *self.streaming.providers.borrow_mut() = providers;

        if source == StreamingSource::Online && !data.get_needs_provider() {
            self.read_mapping(&ui);
            self.load_online();
        }
    }

    fn provider_selection(&self, data: &StreamingData<'_>) -> Option<String> {
        let index = usize::try_from(data.get_provider_index())
            .ok()?
            .checked_sub(1)?;

        self.streaming
            .providers
            .borrow()
            .get(index)
            .map(|provider| provider.id.clone())
    }

    fn source_request(&self) -> Option<(EpisodeCard, StreamingEpisode, String)> {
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
        let weak = Rc::downgrade(self);

        self.cancel_stream_task();
        data.set_busy(true);

        let task = self.ctx.spawn(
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
            move |result| {
                let Some(page) = weak.upgrade() else { return };
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                match result {
                    Ok(()) => {
                        data.set_mapping_open(false);
                        page.load_online();
                    }
                    Err(error) => {
                        data.set_busy(false);
                        data.set_message(error.to_string().into());
                    }
                }
            },
        );

        *self.streaming.task.borrow_mut() = Some(task);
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
        let weak = Rc::downgrade(self);
        let query = OnlineQuery {
            provider: self.provider_selection(&data),
            dub: Some(data.get_dub()),
        };

        self.start_stream_task(&data, "Finding servers and qualities…");
        self.streaming.online.borrow_mut().clear();

        let task = self.ctx.spawn(
            async move { app.online_streams(&episode, query).await },
            move |result| {
                let Some(page) = weak.upgrade() else { return };

                match result {
                    Ok(streams) => {
                        let rows = streams
                            .iter()
                            .map(|stream| StreamRow {
                                title: format!("{} · {}", stream.provider.name, stream.server)
                                    .into(),
                                detail: if stream.quality.is_empty() {
                                    "Automatic quality".into()
                                } else {
                                    stream.quality.as_str().into()
                                },
                                action: "Play".into(),
                                secondary: "Always use".into(),
                                download: "".into(),
                            })
                            .collect();

                        *page.streaming.online.borrow_mut() = streams;
                        page.show_stream_rows(rows, "");
                    }
                    Err(error) => page.show_stream_error(error),
                }
            },
        );

        *self.streaming.task.borrow_mut() = Some(task);
    }

    fn search_torrents(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some((_, episode, _)) = self.source_request() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let query = TorrentQuery {
            provider: self.provider_selection(&data),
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
        self.start_stream_task(&data, "Searching installed providers…");
        self.streaming.files.borrow_mut().take();

        let task = self.ctx.spawn(
            async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                app.search_torrent_releases(&episode, query).await
            },
            move |result| {
                let Some(page) = weak.upgrade() else { return };
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                match result {
                    Ok(mut releases) => {
                        releases.truncate(128);

                        *page.streaming.releases.borrow_mut() = releases;
                        page.publish_releases(&data);
                    }
                    Err(error) => page.show_stream_error(error),
                }
            },
        );

        *self.streaming.task.borrow_mut() = Some(task);
    }

    fn publish_releases(&self, data: &StreamingData<'_>) {
        let releases = self.streaming.releases.borrow();
        let mut order: Vec<_> = (0..releases.len()).collect();
        sort_release_indices(&mut order, data.get_release_sort(), |index| {
            let release = &releases[index];
            (release.seeders, resolution_rank(&release.resolution))
        });
        let rows = order
            .iter()
            .map(|&index| release_row(&releases[index], data.get_tab() == 3))
            .collect();
        let labels: Vec<SharedString> = order
            .iter()
            .map(|&index| release_label(&releases[index]).into())
            .collect();
        let message = if order.is_empty() {
            "No releases match these filters."
        } else {
            ""
        };
        *self.streaming.release_order.borrow_mut() = order;
        data.set_release_labels(ModelRc::new(VecModel::from(labels)));
        self.show_stream_rows(rows, message);
    }

    fn release_at(&self, visible_index: usize) -> Option<TorrentRelease> {
        let index = *self.streaming.release_order.borrow().get(visible_index)?;
        self.streaming.releases.borrow().get(index).cloned()
    }

    fn choose_stream(self: &Rc<Self>, index: i32, secondary: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let data = ui.global::<StreamingData>();

        if data.get_busy() {
            return;
        }

        if data.get_tab() == 1 {
            let Some(stream) = self.streaming.online.borrow().get(index).cloned() else {
                return;
            };

            self.play_online(stream, secondary);

            return;
        }

        if data.get_file_picker() {
            let files = self.streaming.files.borrow();
            let Some((release, files)) = files.as_ref() else {
                return;
            };
            let Some(file) = files.get(index) else { return };

            self.open_stream_player(StreamSelection::Torrent {
                release: release.clone(),
                file: Some(file.index),
            });

            return;
        }

        let Some(release) = self.release_at(index) else {
            return;
        };

        if secondary {
            self.download_debrid(release);
        } else if data.get_tab() == 3 {
            self.open_stream_player(StreamSelection::Debrid {
                release,
                allow_uncached: true,
            });
        } else {
            self.pick_torrent_file(release);
        }
    }

    fn play_online(self: &Rc<Self>, stream: OnlineStream, pinned: bool) {
        let TitleKey::AniList(id) = self.key else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let provider = stream.provider.id.clone();
        let server = stream.server.clone();
        let quality = stream.quality.clone();
        let dub = stream.dub;

        self.ctx.spawn(
            async move {
                app.update_title_streaming(id, move |settings| {
                    settings.online_provider = provider;
                    settings.online_server = server;
                    settings.online_quality = quality;
                    settings.dub = Some(dub);

                    if pinned {
                        settings.source = Some(StreamingSource::Online);
                    }
                })
                .await
            },
            move |result| {
                let Some(page) = weak.upgrade() else { return };

                match result {
                    Ok(()) => page.open_stream_player(StreamSelection::Online(stream)),
                    Err(error) => page.show_stream_error(error),
                }
            },
        );
    }

    fn pick_torrent_file(self: &Rc<Self>, release: TorrentRelease) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let selected = release.clone();

        data.set_file_picker(true);
        self.start_stream_task(&data, "Reading torrent file list…");

        let task = self.ctx.spawn(
            async move { app.torrent_files(&release).await },
            move |result| {
                let Some(page) = weak.upgrade() else { return };

                match result {
                    Ok(files) if files.len() == 1 => {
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
                                detail: format!("{:.1} MiB", file.bytes as f64 / 1_048_576.0)
                                    .into(),
                                action: "Play".into(),
                                secondary: "".into(),
                                download: "Download torrent".into(),
                            })
                            .collect();

                        *page.streaming.files.borrow_mut() = Some((selected, files));
                        page.show_stream_rows(rows, "");
                    }
                    Err(error) => page.show_stream_error(error),
                }
            },
        );

        *self.streaming.task.borrow_mut() = Some(task);
    }

    fn prefer_stream_source(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some(source) = source(ui.global::<StreamingData>().get_tab()) else {
            return;
        };
        let TitleKey::AniList(id) = self.key else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                app.update_title_streaming(id, move |settings| settings.source = Some(source))
                    .await
            },
            move |result| {
                if let Some(page) = weak.upgrade() {
                    match result {
                        Ok(()) => page.ctx.toast("Default source saved for this title."),
                        Err(error) => page.show_stream_error(error),
                    }
                }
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
        let weak = Rc::downgrade(self);

        let selected = if data.get_file_picker() {
            self.streaming
                .files
                .borrow()
                .as_ref()
                .and_then(|(release, files)| {
                    files
                        .get(index)
                        .map(|file| (release.clone(), Some(file.index)))
                })
        } else {
            self.release_at(index).map(|release| (release, None))
        };
        let Some((release, file)) = selected else {
            return;
        };

        data.set_busy(true);
        data.set_message("Preparing torrent download…".into());

        let selected = release.clone();
        let _task = self.ctx.spawn(
            async move {
                app.download_torrent(&episode, &series, &release, file)
                    .await
            },
            move |result| {
                let Some(page) = weak.upgrade() else { return };
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

                data.set_busy(false);

                match result {
                    Ok(()) => {
                        data.set_message("Torrent sent to the configured download client.".into())
                    }
                    Err(StreamingError::FileRequired) => page.pick_torrent_file(selected),
                    Err(error) => page.show_stream_error(error),
                }
            },
        );
    }

    fn download_debrid(self: &Rc<Self>, release: TorrentRelease) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some((episode, _, series)) = self.source_request() else {
            return;
        };
        let data = ui.global::<StreamingData>();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        if !app.settings().is_ok_and(|settings| {
            settings
                .streaming
                .debrid
                .is_some_and(|provider| app.has_debrid_key(provider))
        }) {
            data.set_message("Connect a debrid account to download this release.".into());
            data.set_needs_account(true);

            return;
        }

        data.set_busy(true);
        data.set_message("Waiting for debrid to make this release available…".into());

        let _task = self.ctx.spawn(
            async move {
                app.download_torrent_from_debrid(&episode, &series, &release)
                    .await
            },
            move |result| {
                let Some(page) = weak.upgrade() else { return };
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<StreamingData>();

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

        self.ctx.open(Page::Player(PlayRequest::Streaming {
            episode: Box::new(episode),
            series,
            selection: StreamingPlay(Arc::new(selection)),
        }));
    }

    fn start_stream_task(&self, data: &StreamingData<'_>, message: &str) {
        self.cancel_stream_task();
        data.set_focused_result(-1);
        data.set_rows(ModelRc::default());
        data.set_release_labels(ModelRc::default());
        data.set_busy(true);
        data.set_message(message.into());
    }

    fn cancel_stream_task(&self) {
        if let Some(task) = self.streaming.task.borrow_mut().take() {
            task.abort();
        }
    }

    fn show_stream_rows(&self, rows: Vec<StreamRow>, message: &str) {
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
            data.set_message(error.to_string().into());
            data.set_needs_provider(matches!(
                error,
                StreamingError::NoOnlineProviders | StreamingError::NoTorrentProviders
            ));
            data.set_needs_account(matches!(error, StreamingError::NoDebridAccount));
        }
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
        "Batch release".to_owned()
    } else {
        release.episode.map_or_else(
            || "Single release".into(),
            |number| format!("Episode {number}"),
        )
    }
}

fn resolution_rank(value: &str) -> u32 {
    let value = value.trim().to_ascii_lowercase();
    match value.as_str() {
        "4k" | "uhd" => 2160,
        "2k" => 1440,
        _ => value
            .split_once('x')
            .map_or(value.as_str(), |(_, height)| height)
            .trim_end_matches(['p', 'i'])
            .parse()
            .unwrap_or_default(),
    }
}

fn sort_release_indices(order: &mut [usize], sort: i32, key: impl Fn(usize) -> (i64, u32)) {
    // Stable sort preserves provider ranking for ties. Never sort the backing
    // releases themselves: choosing or downloading a row resolves its index.
    match sort {
        1 => order.sort_by_key(|&index| Reverse(key(index).0)),
        2 => order.sort_by_key(|&index| Reverse(key(index).1)),
        _ => (),
    }
}

fn release_row(release: &TorrentRelease, debrid: bool) -> StreamRow {
    let seeders = format!("{} seeders", release.seeders);
    let quality = if release.best_release {
        "Best release"
    } else {
        ""
    };

    let detail = [
        release.provider.name.as_str(),
        release.release_group.as_str(),
        release.resolution.as_str(),
        seeders.as_str(),
        release.size.as_str(),
        release.date.as_str(),
        quality,
    ]
    .into_iter()
    .filter(|item| !item.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");

    StreamRow {
        title: release.name.as_str().into(),
        detail: detail.into(),
        action: if debrid {
            "Play via debrid".into()
        } else {
            "Play".into()
        },
        secondary: "Download via debrid".into(),
        download: if debrid {
            "".into()
        } else {
            "Download torrent".into()
        },
    }
}

#[cfg(test)]
mod selector_tests {
    use super::{resolution_rank, sort_release_indices};

    #[test]
    fn release_sort_recognizes_reported_resolutions() {
        assert_eq!(resolution_rank("1080p"), 1080);
        assert_eq!(resolution_rank("1920x1080"), 1080);
        assert_eq!(resolution_rank("4K"), 2160);
        assert_eq!(resolution_rank("unknown"), 0);
    }
    #[test]
    fn release_row_order_maps_back_to_original_provider_rows() {
        let releases = [(30, 1080), (12, 2160), (42, 720), (30, 1080)];
        let order = |sort| {
            let mut rows = [0, 1, 2, 3];
            sort_release_indices(&mut rows, sort, |index| releases[index]);
            rows
        };
        assert_eq!(order(0), [0, 1, 2, 3]);
        assert_eq!(order(1), [2, 0, 3, 1]);
        assert_eq!(order(2), [1, 0, 3, 2]);
        assert_eq!(releases[order(2)[0]], (12, 2160));
    }
}
