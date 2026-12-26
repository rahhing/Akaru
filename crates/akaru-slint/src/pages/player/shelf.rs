use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use akaru_app::{
    Availability, Card, EpisodeCard, EpisodeRef, ServerSeason, ServerTitleView, TitleKey,
    TitleKind, TitleView, Vector, View,
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tokio::task::AbortHandle;

use super::{PlayerController, Prepared, Remote, statistics::joined, up_next};
use crate::{
    DownloadPhase, PlayerEpisode, SettingsData, VideoData,
    cards::episode_label,
    diff_model::sync_rows,
    navigation::PlayRequest,
    pages::{
        downloads::live::{LiveDownloads, Transfer},
        title::{added_to_downloads, season_index, watched_episode},
    },
    playback,
};

pub(crate) struct Shelf {
    card: Card,
    overview: String,
    seasons: Vec<ServerSeason>,
    episodes: View<EpisodeCard>,
}

struct Group {
    name: String,
    number: Option<u32>,
    episodes: Vector<EpisodeCard>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Playing {
    server: Option<TitleKey>,
    title: Option<(TitleKey, EpisodeRef)>,
    film: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    group: usize,
    index: usize,
}

pub(super) struct Told {
    pub kind: TitleKind,
    pub place: Option<String>,
    pub year: u16,
    pub length: Option<Duration>,
    pub score: Option<u8>,
    pub genres: Vec<String>,
    pub story: String,
    pub episodes: u32,
}

#[derive(Default)]
pub(super) struct State {
    shelf: RefCell<Option<Rc<Shelf>>>,
    downloads: RefCell<Option<Rc<LiveDownloads>>>,
    task: RefCell<Option<AbortHandle>>,
    asked: Cell<bool>,
    open: Cell<bool>,
    beside: Cell<bool>,
    season: Cell<usize>,
    listed: RefCell<Vec<(EpisodeCard, SharedString)>>,
    rows: RefCell<Rc<VecModel<PlayerEpisode>>>,
}

impl Shelf {
    pub(crate) fn new(
        view: &TitleView,
        episodes: &View<EpisodeCard>,
        seasons: &[ServerSeason],
    ) -> Self {
        Self {
            card: view.card.clone(),
            overview: view.overview.clone(),
            seasons: seasons.to_vec(),
            episodes: episodes.clone(),
        }
    }

    fn loaded(view: ServerTitleView) -> Self {
        let seasons: Vec<ServerSeason> = view.seasons.snapshot().iter().cloned().collect();

        Self::new(&view.title, &view.title.episodes, &seasons)
    }

    fn groups(&self) -> Vec<Group> {
        if self.seasons.is_empty() {
            return vec![Group {
                name: "Episodes".into(),
                number: None,
                episodes: self.episodes.snapshot(),
            }];
        }

        self.seasons
            .iter()
            .map(|season| Group {
                name: season.name.clone(),
                number: season.number,
                episodes: season.episodes.snapshot(),
            })
            .collect()
    }

    fn is_film(&self, playing: &Playing) -> bool {
        self.card.kind == TitleKind::Movie
            && playing.film
            && (playing.server.as_ref().is_some_and(|key| {
                *key == self.card.key || holds(&self.card.playable_sources, key)
            }) || playing
                .title
                .as_ref()
                .is_some_and(|(title, _)| *title == self.card.key))
    }
}

fn holds(sources: &[Availability], key: &TitleKey) -> bool {
    let TitleKey::Server { server, item } = key else {
        return false;
    };

    sources.iter().any(|source| {
        matches!(
            source,
            Availability::ServerItem { server: on, item: copy, .. } if on == server && copy == item
        )
    })
}

fn spot_of(groups: &[Group], wanted: impl Fn(&EpisodeCard) -> bool) -> Option<Spot> {
    groups.iter().enumerate().find_map(|(group, season)| {
        season
            .episodes
            .iter()
            .position(&wanted)
            .map(|index| Spot { group, index })
    })
}

fn find(groups: &[Group], playing: &Playing) -> Option<Spot> {
    let same_copy = playing
        .server
        .as_ref()
        .and_then(|key| spot_of(groups, |episode| holds(&episode.availability, key)));

    same_copy.or_else(|| {
        let (title, reference) = playing.title.as_ref()?;

        spot_of(groups, |episode| {
            episode.title_key == *title && episode.reference == *reference
        })
    })
}

fn following(groups: &[Group], spot: Spot) -> Option<Spot> {
    let here = groups.get(spot.group)?;

    if spot.index + 1 < here.episodes.len() {
        return Some(Spot {
            index: spot.index + 1,
            ..spot
        });
    }

    let after = here.number.filter(|number| *number > 0)?;

    groups
        .iter()
        .enumerate()
        .filter(|(_, group)| {
            group.number.is_some_and(|number| number > after) && !group.episodes.is_empty()
        })
        .min_by_key(|(_, group)| group.number)
        .map(|(group, _)| Spot { group, index: 0 })
}

fn same_place(episode: &EpisodeCard, playing: &Prepared) -> Option<Availability> {
    if let Some(remote) = &playing.remote {
        let TitleKey::Server { server, .. } = remote.key() else {
            return None;
        };

        return episode
            .availability
            .iter()
            .find(
                |source| matches!(source, Availability::ServerItem { server: on, .. } if on == server),
            )
            .cloned();
    }

    playing.local.as_ref()?;
    episode
        .availability
        .iter()
        .find(|source| matches!(source, Availability::LocalFile(_)))
        .cloned()
}

fn playing(playback: &Prepared) -> Option<Playing> {
    if playback.live.is_some() || playback.trailer.is_some() || playback.link.is_some() {
        return None;
    }

    if let Some(streaming) = &playback.streaming {
        let episode = &streaming.item.episode;

        return Some(Playing {
            server: None,
            title: Some((episode.title_key.clone(), episode.reference.clone())),
            film: episode.reference == EpisodeRef::Movie,
        });
    }

    let title = playback.tracking.as_ref().map(|tracking| {
        let identity = tracking.identity();

        (identity.title.clone(), identity.episode.clone())
    });
    let server = playback
        .remote
        .as_ref()
        .filter(|remote| !remote.session().is_audio())
        .map(Remote::key)
        .cloned();
    let film = match &playback.remote {
        Some(remote) => remote.session().episode().is_none(),
        None => title
            .as_ref()
            .is_some_and(|(_, episode)| *episode == EpisodeRef::Movie),
    };

    (server.is_some() || title.is_some()).then_some(Playing {
        server,
        title,
        film,
    })
}

impl State {
    pub(super) fn is_open(&self) -> bool {
        self.open.get()
    }

    pub(super) fn keep_beside(&self, beside: bool) {
        self.beside.set(beside);
    }

    pub(super) fn is_asking(&self) -> bool {
        self.task.borrow().is_some()
    }

    fn is_listed(&self) -> bool {
        self.open.get() || self.beside.get()
    }

    pub(super) fn change_item(&self) {
        self.asked.set(false);
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
    }

    pub(super) fn artwork(&self, url: &str, image: &Image) {
        let rows = self.rows.borrow().clone();

        for (index, (_, art)) in self.listed.borrow().iter().enumerate() {
            if art == url
                && let Some(mut row) = rows.row_data(index).filter(|row| !row.hidden)
            {
                row.art = image.clone();
                rows.set_row_data(index, row);
            }
        }
    }
}

impl PlayerController {
    pub(super) fn secrets(&self) -> Secrets {
        self.ctx
            .ui
            .upgrade()
            .map(|ui| Secrets::read(&ui.global::<SettingsData>()))
            .unwrap_or_default()
    }

    fn playing_item(&self) -> Option<Playing> {
        playing(&self.playback.borrow())
    }

    pub(super) fn has_episodes(&self) -> bool {
        self.playing_item().is_some_and(|playing| !playing.film)
    }

    pub(super) fn playing_title(&self) -> Option<TitleKey> {
        let playing = self.playing_item()?;

        self.known_shelf(&playing)
            .map(|shelf| shelf.card.key.clone())
            .or_else(|| playing.title.map(|(title, _)| title))
            .or(playing.server)
    }

    fn known_shelf(&self, playing: &Playing) -> Option<Rc<Shelf>> {
        let own = self.shelf.shelf.borrow().clone();
        let left_by_title_page = self.ctx.shelf.borrow().clone();

        own.into_iter()
            .chain(left_by_title_page)
            .find(|shelf| {
                if playing.film {
                    shelf.is_film(playing)
                } else {
                    find(&shelf.groups(), playing).is_some()
                }
            })
            .inspect(|shelf| {
                self.shelf.shelf.replace(Some(shelf.clone()));
            })
    }

    fn playing_spot(&self) -> Option<Spot> {
        let playing = self.playing_item()?;
        let shelf = self.known_shelf(&playing)?;

        find(&shelf.groups(), &playing)
    }

    pub(super) fn ask_for_shelf(&self) {
        let Some(playing) = self.playing_item() else {
            return;
        };

        if self.known_shelf(&playing).is_some()
            || self.ctx.sample.get()
            || self.shelf.asked.replace(true)
        {
            return;
        }

        let Some(key) = playing
            .server
            .or_else(|| playing.title.map(|(title, _)| title))
        else {
            return;
        };
        let app = std::sync::Arc::downgrade(&self.ctx.app);
        let weak = self.me.clone();

        self.shelf.task.replace(Some(self.ctx.spawn(
            async move {
                let app = app.upgrade()?;

                app.catalog_title(key).await.ok()
            },
            move |view| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };

                controller.shelf.task.take();
                if let Some(view) = view {
                    controller
                        .shelf
                        .shelf
                        .replace(Some(Rc::new(Shelf::loaded(view))));
                }
                controller.shelf_arrived();
            },
        )));
    }

    fn shelf_arrived(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        if self.shelf.is_listed() {
            self.list_episodes(&data, None);
        }

        self.tell_about_title(&data);

        if self.shelf.is_open() {
            self.focus_current_episode();
        }

        if data.get_resting() {
            self.describe_pause(&data);
        }
    }

    pub(super) fn list_episodes(&self, data: &VideoData<'_>, season: Option<usize>) {
        let shelf = self
            .playing_item()
            .and_then(|playing| self.known_shelf(&playing).map(|shelf| (shelf, playing)))
            .or_else(|| {
                let shelf = self.shelf.shelf.borrow().clone()?;

                Some((shelf, self.playing_item()?))
            });
        let Some((shelf, playing)) = shelf else {
            self.forget_episodes(data);
            return;
        };
        let groups = shelf.groups();

        let current = find(&groups, &playing);

        let season = season
            .or(current.map(|spot| spot.group))
            .unwrap_or_else(|| {
                season_index(
                    shelf
                        .seasons
                        .iter()
                        .map(|season| (&season.key, season.number)),
                    None,
                )
            })
            .min(groups.len().saturating_sub(1));
        let Some(group) = groups.get(season) else {
            return;
        };
        let current = current
            .filter(|spot| spot.group == season)
            .map(|spot| spot.index);

        let settings = self.secrets();
        let downloads = self.shelf.downloads.borrow().clone();
        let mut listed = Vec::with_capacity(group.episodes.len());

        let rows: Vec<PlayerEpisode> = group
            .episodes
            .iter()
            .enumerate()
            .map(|(index, episode)| {
                let watched = watched_episode(&self.ctx.app, &shelf.card, episode);
                let row = self.ctx.cards.episode_row(episode, watched);
                let playing = current == Some(index);

                let secret = !watched && !playing;
                let hidden = secret && settings.thumbnails;
                let progress = shelf
                    .card
                    .progress
                    .as_ref()
                    .filter(|progress| progress.episode == episode.reference)
                    .map_or(0.0, |progress| {
                        crate::cards::fraction(progress.position, progress.duration)
                    });

                listed.push((episode.clone(), row.thumbnail_url.clone()));

                PlayerEpisode {
                    key: format!("{season}:{index}").into(),
                    title: if (secret && settings.titles) || row.title == row.label {
                        SharedString::default()
                    } else {
                        row.title
                    },
                    number: row.label,
                    detail: row.length,
                    art: if hidden {
                        Image::default()
                    } else {
                        row.thumbnail
                    },
                    progress: if playing {
                        data.get_progress()
                    } else {
                        progress
                    },
                    watched,
                    current: playing,
                    hidden,
                    savable: downloads.is_some() && !episode.availability.is_empty(),
                    transfer: downloads
                        .as_ref()
                        .map(|downloads| downloads.episode(&shelf.card.key, episode))
                        .unwrap_or_default(),
                }
            })
            .collect();
        let seasons: Vec<SharedString> = groups
            .iter()
            .map(|group| group.name.as_str().into())
            .collect();
        let shown = self.shelf.rows.borrow().clone();

        self.shelf.season.set(season);
        self.shelf.listed.replace(listed);

        sync_rows(&shown, &rows);

        if !data.get_seasons().iter().eq(seasons.iter().cloned()) {
            data.set_seasons(ModelRc::new(VecModel::from(seasons)));
        }
        data.set_season(i32::try_from(season).unwrap_or_default());
        data.set_episodes(shown.into());
        data.set_current_episode(
            current
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1),
        );
        self.rebuild(self.menu_open());
    }

    pub(super) fn forget_episodes(&self, data: &VideoData<'_>) {
        self.shelf.listed.borrow_mut().clear();
        self.shelf.rows.replace(Rc::default());
        data.set_seasons(ModelRc::default());
        data.set_episodes(ModelRc::default());
        data.set_current_episode(-1);
    }

    pub(super) fn follow_downloads(&self) {
        if self.shelf.downloads.borrow().is_some() {
            return;
        }

        let weak = self.me.clone();
        let downloads = LiveDownloads::watch(&self.ctx, move |_, before, after| {
            if let Some(controller) = weak.upgrade() {
                controller.download_changed(before, after);
            }
        });

        self.shelf.downloads.replace(Some(downloads));
    }

    fn download_changed(&self, before: &Transfer, after: &Transfer) {
        let (Some(shelf), Some(downloads)) = (
            self.shelf.shelf.borrow().clone(),
            self.shelf.downloads.borrow().clone(),
        ) else {
            return;
        };
        let title = &shelf.card.key;

        for (index, (episode, _)) in self.shelf.listed.borrow().iter().enumerate() {
            if before.matches(title, episode) || after.matches(title, episode) {
                self.mark_download(index, |row| {
                    row.transfer = downloads.episode(title, episode);
                });
            }
        }
    }

    fn mark_download(&self, index: usize, mark: impl FnOnce(&mut PlayerEpisode)) {
        let rows = self.shelf.rows.borrow().clone();

        if let Some(mut row) = rows.row_data(index) {
            mark(&mut row);
            rows.set_row_data(index, row);
        }
    }

    pub(super) fn save_episode(&self, key: &str) {
        let index = self
            .shelf
            .rows
            .borrow()
            .iter()
            .position(|row| row.key == key);
        let Some((index, episode)) =
            index.and_then(|index| Some((index, self.shelf.listed.borrow().get(index)?.0.clone())))
        else {
            return;
        };

        self.mark_download(index, |row| row.transfer.phase = DownloadPhase::Queued);

        let app = self.ctx.app.clone();
        let key = key.to_owned();
        let weak = self.me.clone();

        self.ctx.spawn(
            async move { app.download_episode(&episode).await },
            move |result| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };

                match result {
                    Ok(outcome) => controller
                        .ctx
                        .toast(&added_to_downloads(usize::from(outcome.is_new()))),

                    Err(error) => {
                        controller.refuse_download(&key);
                        controller.ctx.toast(&crate::text::explain(&error));
                    }
                }
            },
        );
    }

    fn refuse_download(&self, key: &str) {
        let index = self
            .shelf
            .rows
            .borrow()
            .iter()
            .position(|row| row.key == key && row.transfer.key.is_empty());

        if let Some(index) = index {
            self.mark_download(index, |row| row.transfer.phase = DownloadPhase::Rejected);
        }
    }

    pub(super) fn follow_progress(&self, data: &VideoData<'_>) {
        if !self.shelf.is_listed() {
            return;
        }

        let rows = self.shelf.rows.borrow().clone();
        let Ok(index) = usize::try_from(data.get_current_episode()) else {
            return;
        };
        let progress = data.get_progress();

        if let Some(mut row) = rows
            .row_data(index)
            .filter(|row| (row.progress - progress).abs() >= 0.002)
        {
            row.progress = progress;
            rows.set_row_data(index, row);
        }
    }

    pub(super) fn toggle_episodes(&self) {
        if self.shelf.is_open() {
            self.close_episodes();
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade().filter(|_| self.has_episodes()) else {
            return;
        };
        let data = ui.global::<VideoData>();

        if self.menu_open() {
            self.close_menu();
        }

        self.ask_for_shelf();
        self.shelf.open.set(true);
        self.list_episodes(&data, None);
        data.set_episodes_open(true);
        self.rebuild(false);
        self.focus_current_episode();
        self.disturb();
        self.show_controls();
    }

    pub(super) fn close_episodes(&self) {
        if !self.shelf.open.replace(false) {
            return;
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<VideoData>().set_episodes_open(false);
        }
        self.rebuild(self.menu_open());
        self.focus_control(super::controls::EPISODES);
        self.disturb();
        self.show_controls();
    }

    pub(super) fn choose_season(&self, season: i32) {
        let (Some(ui), Ok(season)) = (self.ctx.ui.upgrade(), usize::try_from(season)) else {
            return;
        };

        self.list_episodes(&ui.global::<VideoData>(), Some(season));
        self.focus_current_episode();
        self.disturb();
    }

    pub(super) fn play_listed(&self, index: usize) {
        let key = self
            .shelf
            .rows
            .borrow()
            .row_data(index)
            .map(|row| row.key.to_string());

        if let Some(key) = key {
            self.play_episode(&key);
        }
    }

    pub(super) fn play_episode(&self, key: &str) {
        let index = self
            .shelf
            .rows
            .borrow()
            .iter()
            .position(|row| row.key == key);
        let Some(index) = index else {
            return;
        };
        let Some((episode, _)) = self.shelf.listed.borrow().get(index).cloned() else {
            return;
        };

        let chosen = Spot {
            group: self.shelf.season.get(),
            index,
        };

        if self.playing_spot() == Some(chosen) {
            self.close_episodes();
            return;
        }

        let streaming = self
            .playback
            .borrow()
            .streaming
            .as_ref()
            .map(|streaming| streaming.item.clone());

        if let Some(item) = streaming {
            self.close_episodes();
            self.play_stream_next(item.for_episode(&episode));
            return;
        }

        if episode.availability.is_empty() {
            self.ctx.toast("This episode isn’t in your library yet");
            return;
        }

        self.close_episodes();
        self.play_copy(episode);
    }

    fn play_copy(&self, episode: EpisodeCard) {
        let chosen = same_place(&episode, &self.playback.borrow());
        let series = self.playback.borrow().series.clone();

        let request = PlayRequest::Catalog {
            episode: Box::new(episode),
            chosen,
            series,
        };

        self.cancel_next();

        let app = std::sync::Arc::downgrade(&self.ctx.app);
        let clip = self.ctx.clip.clone();
        let weak = self.me.clone();
        let mut binge = self.binge.borrow_mut();

        let ticket = binge.ticket.clone();

        binge.task = Some(self.ctx.spawn(
            async move {
                let app = app.upgrade()?;

                Some(playback::prepare(&app, request, clip).await)
            },
            move |result| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };
                let mut binge = controller.binge.borrow_mut();

                if !binge.current(&ticket) {
                    return;
                }
                binge.task.take();
                drop(binge);

                match result {
                    Some(Ok(prepared)) => {
                        controller.remember_previous();
                        controller.replace_playback(prepared);
                    }
                    Some(Err(error)) => controller.ctx.toast(&error.to_string()),
                    None => {}
                }
            },
        ));
    }

    pub(super) fn tell_of_title(&self) -> Option<Told> {
        let playing = self.playing_item()?;
        let shelf = self.known_shelf(&playing)?;
        let groups = shelf.groups();

        let episode = find(&groups, &playing).map(|spot| {
            (
                &groups[spot.group],
                &groups[spot.group].episodes[spot.index],
            )
        });

        let place = episode.filter(|_| !playing.film).map(|(season, episode)| {
            joined([
                (groups.len() > 1).then(|| season.name.clone()),
                Some(episode_label(&episode.reference)),
            ])
        });
        let length = self.session.snapshot().duration.or_else(|| {
            let (_, episode) = episode?;

            episode.duration.map(Into::into)
        });

        Some(Told {
            kind: shelf.card.kind,
            place,
            year: shelf.card.year,
            length,
            score: shelf.card.score,
            genres: shelf.card.genres.clone(),
            story: self.story_of(&playing, &shelf),
            episodes: match groups.as_slice() {
                [only] => u32::try_from(only.episodes.len()).unwrap_or_default(),
                _ => 0,
            },
        })
    }

    fn story_of(&self, playing: &Playing, shelf: &Shelf) -> String {
        if playing.film {
            return shelf.overview.trim().to_owned();
        }

        let groups = shelf.groups();
        let hides_stories = self.secrets().descriptions;

        find(&groups, playing)
            .map(|spot| &groups[spot.group].episodes[spot.index])
            .filter(|episode| {
                !hides_stories || watched_episode(&self.ctx.app, &shelf.card, episode)
            })
            .map(|episode| episode.overview.trim().to_owned())
            .unwrap_or_default()
    }

    pub(super) fn describe_pause(&self, data: &VideoData<'_>) {
        let settings = self.secrets();
        let playing = self.playing_item();
        let known = playing
            .as_ref()
            .and_then(|playing| self.known_shelf(playing));

        let story = playing
            .as_ref()
            .zip(known.as_ref())
            .map(|(playing, shelf)| self.story_of(playing, shelf))
            .unwrap_or_default();

        data.set_story(story.into());

        if !data.get_up_next().is_empty() {
            return;
        }

        let ready = self.binge.borrow().card.is_some();

        if ready {
            if let Some(card) = &self.binge.borrow().card {
                card.publish_details(data, settings);
            }
            return;
        }

        if self.ctx.app.has_queued_items() {
            return;
        }

        let next = playing.zip(known).and_then(|(playing, shelf)| {
            let groups = shelf.groups();
            let spot = following(&groups, find(&groups, &playing)?)?;

            let group = &groups[spot.group];
            let episode = &group.episodes[spot.index];

            if self.playback.borrow().streaming.is_none() && episode.availability.is_empty() {
                return None;
            }

            let watched = watched_episode(&self.ctx.app, &shelf.card, episode);
            let row = self.ctx.cards.episode_row(episode, watched);

            Some(up_next::Card::for_episode(
                episode,
                &shelf.card.title,
                group.number,
                row.thumbnail,
                !watched,
            ))
        });

        if let Some(card) = next {
            card.publish_details(data, settings);
        }
    }

    pub(super) fn forget_pause(&self, data: &VideoData<'_>) {
        data.set_story(SharedString::default());
        if data.get_up_next().is_empty() {
            up_next::clear(data);
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Secrets {
    pub titles: bool,
    pub thumbnails: bool,
    pub descriptions: bool,
}

impl Secrets {
    pub(super) fn read(settings: &SettingsData<'_>) -> Self {
        Self {
            titles: settings.get_hide_spoiler_titles(),
            thumbnails: settings.get_hide_spoiler_thumbnails(),
            descriptions: settings.get_hide_spoiler_descriptions(),
        }
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{ServerId, ServerItemId};

    use super::*;

    fn key(item: &str) -> TitleKey {
        TitleKey::Server {
            server: ServerId::new("shelf"),
            item: ServerItemId::new(item),
        }
    }

    fn episode(number: u32, item: &str) -> EpisodeCard {
        EpisodeCard {
            title_key: key("series"),
            reference: EpisodeRef::Main { number },
            season: None,
            title: format!("Chapter {number}"),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: vec![Availability::ServerItem {
                server: ServerId::new("shelf"),
                item: ServerItemId::new(item),
                version: None,
            }],
        }
    }

    fn group(number: Option<u32>, items: &[&str]) -> Group {
        Group {
            name: String::new(),
            number,
            episodes: items
                .iter()
                .zip(1..)
                .map(|(item, number)| episode(number, item))
                .collect(),
        }
    }

    fn seasons() -> Vec<Group> {
        vec![
            group(Some(0), &["special"]),
            group(Some(2), &["b1"]),
            group(Some(1), &["a1", "a2"]),
        ]
    }

    fn on_server(item: &str) -> Playing {
        Playing {
            server: Some(key(item)),
            title: Some((key("series"), EpisodeRef::Main { number: 1 })),
            film: false,
        }
    }

    #[test]
    fn the_server_copy_decides_which_episode_is_playing() {
        assert_eq!(
            find(&seasons(), &on_server("a2")),
            Some(Spot { group: 2, index: 1 })
        );
        assert_eq!(
            find(&seasons(), &on_server("b1")),
            Some(Spot { group: 1, index: 0 })
        );
    }

    #[test]
    fn an_unlisted_server_copy_is_found_by_its_title_and_number() {
        let seasons = vec![group(Some(1), &["a1", "a2"])];

        assert_eq!(
            find(&seasons, &on_server("other copy")),
            Some(Spot { group: 0, index: 0 })
        );
    }

    #[test]
    fn a_streamed_episode_is_found_by_its_title_and_number() {
        let playing = Playing {
            server: None,
            title: Some((key("series"), EpisodeRef::Main { number: 2 })),
            film: false,
        };

        assert_eq!(
            find(&seasons(), &playing),
            Some(Spot { group: 2, index: 1 })
        );
        assert_eq!(
            find(
                &seasons(),
                &Playing {
                    title: Some((key("other"), EpisodeRef::Main { number: 2 })),
                    ..playing
                }
            ),
            None
        );
    }

    #[test]
    fn the_last_episode_of_a_season_is_followed_by_the_next_season() {
        let seasons = seasons();
        let after = |group, index| following(&seasons, Spot { group, index });

        assert_eq!(after(2, 0), Some(Spot { group: 2, index: 1 }));
        assert_eq!(after(2, 1), Some(Spot { group: 1, index: 0 }));
        assert_eq!(after(1, 0), None);
        assert_eq!(after(0, 0), None);
    }
}
