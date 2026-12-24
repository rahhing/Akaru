mod playback;
mod transport;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    num::NonZeroUsize,
    rc::Rc,
    time::Duration,
};

use akaru_app::{MediaError, MusicDetail, MusicItem, MusicKind, MusicTab, TitleKey};
use akaru_focus::{
    Direction, Flow, Focus, Intent, Navigator, Row, RowId, Section, SectionId, Target,
};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use tokio::task::AbortHandle;

pub use self::playback::MusicPlayback;
use self::transport::Action;
use crate::{
    AppWindow, Ids, MusicAction, MusicCardData, MusicControl, MusicData, MusicMode, Notice,
    NoticeAct, NoticeKind,
    artwork::Kind,
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{Context, Controller, Saved, notice, player::format_time},
};

const HEADER: i32 = 0;
const BUTTONS: i32 = 1;
const PLAYED: i32 = 2;
const ADDED: i32 = 3;
const CARDS: i32 = 4;
const TRACKS: i32 = 5;
const MINI: i32 = 6;

fn transport(data: &MusicData<'_>, index: usize) {
    match index {
        0 => data.invoke_control(MusicControl::Previous),
        1 => data.invoke_control(MusicControl::PlayPause),
        2 if data.get_can_next() => data.invoke_control(MusicControl::Next),
        _ => {}
    }
}

fn player_navigation() -> Navigator {
    let section = SectionId(0);
    let mut nav = Navigator::new();

    nav.set_section(Section::new(section).with_rows([
        Row::new(RowId(0), Flow::Horizontal, focus::keyed([0, 1])),
        Row::new(RowId(1), Flow::Horizontal, focus::keyed([2])),
        Row::new(RowId(2), Flow::Horizontal, focus::keyed([3, 4, 5])),
        Row::new(RowId(3), Flow::Horizontal, focus::keyed([6, 7, 9])),
        Row::new(RowId(4), Flow::Horizontal, focus::keyed([8])),
    ]));
    nav.focus_on(Target::item(section, RowId(2), focus::key(4)));
    nav
}

fn player_key(data: &MusicData<'_>, nav: &mut Navigator, intent: Intent) {
    if matches!(intent, Intent::Back | Intent::Dismiss) {
        if data.get_queue_open() {
            data.set_queue_open(false);
            data.set_queue_focus(-1);
        } else {
            data.set_expanded(false);
        }
        return;
    }
    if data.get_queue_open() {
        let count = data.get_queue().row_count() as i32;

        if count == 0 {
            return;
        }

        let selected = match data.get_queue_focus() {
            -1 => data.get_queue_index(),
            index => index,
        }
        .clamp(0, count - 1);

        match intent {
            Intent::Move(Direction::Up) => data.set_queue_focus((selected - 1).max(0)),
            Intent::Move(Direction::Down) => data.set_queue_focus((selected + 1).min(count - 1)),
            Intent::Activate => data.invoke_jump(selected),
            _ => {}
        }
        return;
    }

    let Some(current) = nav.focus().map(focus::item_value) else {
        return;
    };

    match intent {
        Intent::Move(direction) => {
            let delta = match direction {
                Direction::Left => -0.05,
                Direction::Right => 0.05,
                _ => 0.0,
            };
            if current == 2 && delta != 0.0 {
                if data.get_seekable() {
                    data.invoke_seek((data.get_progress() + delta).clamp(0.0, 1.0));
                }
            } else if current == 8 && delta != 0.0 {
                data.invoke_set_volume((data.get_volume() + delta).clamp(0.0, 1.0));
            } else {
                nav.navigate(direction);
            }
        }
        Intent::Activate => match current {
            0 => data.set_expanded(false),
            1 => data.set_queue_open(true),
            3..=5 => transport(data, (current - 3) as usize),
            6 => data.invoke_control(MusicControl::Shuffle),
            7 => data.invoke_control(MusicControl::Repeat),
            9 => data.invoke_control(MusicControl::Stop),
            _ => {}
        },
        Intent::Menu => data.set_queue_open(true),
        _ => {}
    }
    data.set_player_focus(nav.focus().map_or(-1, focus::item_value));
}

#[derive(Default)]
struct Shelf {
    items: Vec<MusicItem>,
    model: Rc<VecModel<MusicCardData>>,
    artwork: Vec<String>,
    rows: HashMap<String, Vec<usize>>,
}

pub struct MusicController {
    ctx: Rc<Context>,
    playback: Rc<MusicPlayback>,
    focus: RefCell<PageFocus>,
    header: RefCell<Option<MusicItem>>,
    shelves: RefCell<[Shelf; 6]>,
    columns: Cell<NonZeroUsize>,
    tab_task: RefCell<Option<AbortHandle>>,
    jobs: RefCell<Vec<AbortHandle>>,
    detail: Option<MusicKind>,
}

impl MusicController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        playback: &Rc<MusicPlayback>,
        detail: Option<(TitleKey, MusicKind)>,
    ) -> Rc<Self> {
        let data = ui.global::<MusicData>();
        let ctrl = Rc::new(Self {
            ctx: ctx.clone(),
            playback: playback.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_music()),
                Exit::ToHistory,
            )),
            header: RefCell::new(None),
            shelves: RefCell::new(std::array::from_fn(|_| Shelf::default())),
            columns: Cell::new(NonZeroUsize::MIN),
            tab_task: RefCell::default(),
            jobs: RefCell::default(),
            detail: detail.as_ref().map(|(_, kind)| *kind),
        });
        let mode = match ctrl.detail {
            None | Some(MusicKind::Track) => MusicMode::Library,
            Some(MusicKind::Album) => MusicMode::Album,
            Some(MusicKind::Artist) => MusicMode::Artist,
            Some(MusicKind::Playlist) => MusicMode::Playlist,
        };

        data.set_playing_track(-1);
        data.set_mode(mode);
        data.set_header(MusicCardData::default());
        data.set_played(ModelRc::default());
        data.set_added(ModelRc::default());
        data.set_cards(ModelRc::default());
        data.set_tracks(ModelRc::default());
        data.set_scroll(0.0);
        data.set_notice(notice::loading());

        {
            let mut focus = ctrl.focus.borrow_mut();

            let content = focus.content();

            focus.prefer(Target::row(content, focus::row(BUTTONS)));
        }

        let weak = Rc::downgrade(&ctrl);

        data.on_playback_changed(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.sync_playing();
                ctrl.update_focus();
            }
        });

        let weak = Rc::downgrade(&ctrl);

        data.on_open(move |group, index| {
            if let (Ok(index), Some(ctrl)) = (usize::try_from(index), weak.upgrade()) {
                ctrl.open_entry(group, index);
            }
        });

        let weak = Rc::downgrade(&ctrl);

        data.on_view_art(move |group, index| {
            if let (Ok(index), Some(ctrl)) = (usize::try_from(index), weak.upgrade()) {
                ctrl.request_art(group, index);
            }
        });

        let weak = Rc::downgrade(&ctrl);

        data.on_tab_selected(move |index| {
            if let Some(ctrl) = weak.upgrade()
                && let Some(tab) = tabs().get(index as usize)
            {
                ctrl.load_tab(*tab);
            }
        });

        let weak = Rc::downgrade(&ctrl);

        data.on_action(move |action, index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.action(action, usize::try_from(index).ok());
            }
        });

        let weak = Rc::downgrade(&ctrl);

        data.on_columns(move |columns| {
            if let Some(ctrl) = weak.upgrade()
                && let Some(columns) = NonZeroUsize::new(columns as usize)
                && ctrl.columns.replace(columns) != columns
            {
                ctrl.update_focus();
            }
        });

        if let Some((key, kind)) = detail {
            ctrl.load_detail(key, kind);
        } else {
            ctrl.load_home();
            ctrl.load_tab(playback.tab.get());
        }

        ctrl
    }

    fn says_it_is_offline(&self) -> bool {
        let is_offline = self.ctx.app.is_offline_mode();

        if is_offline {
            self.notify(notice::offline());
            self.update_focus();
        }

        is_offline
    }

    fn load_home(self: &Rc<Self>) {
        if self.says_it_is_offline() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task = self
            .ctx
            .spawn(async move { app.music_home().await }, move |result| {
                let Some(ctrl) = weak.upgrade() else {
                    return;
                };
                if let Ok(home) = result {
                    ctrl.shelf(PLAYED, home.recently_played);
                    ctrl.shelf(ADDED, home.recently_added);
                    ctrl.update_focus();
                }
            });

        self.jobs.borrow_mut().push(task);
    }

    fn load_tab(self: &Rc<Self>, tab: MusicTab) {
        if self.detail.is_some() {
            return;
        }

        if let Some(task) = self.tab_task.borrow_mut().take() {
            task.abort();
        }

        self.playback.tab.set(tab);
        self.shelf(CARDS, Vec::new());
        self.shelf(TRACKS, Vec::new());
        self.notify(notice::loading());
        self.update_focus();

        if let Some(ui) = self.ctx.ui.upgrade() {
            let index = tabs()
                .iter()
                .position(|choice| *choice == tab)
                .unwrap_or_default();

            let data = ui.global::<MusicData>();

            data.set_tab(index as i32);
            data.set_scroll(0.0);
        }

        if self.says_it_is_offline() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task = self
            .ctx
            .spawn(async move { app.music_items(tab).await }, move |result| {
                let Some(ctrl) = weak.upgrade() else {
                    return;
                };

                if ctrl.playback.tab.get() != tab {
                    return;
                }

                match result {
                    Ok(items) => {
                        let group = if tab == MusicTab::Songs {
                            TRACKS
                        } else {
                            CARDS
                        };

                        ctrl.notify(if items.is_empty() {
                            empty(tab)
                        } else {
                            Notice::default()
                        });
                        ctrl.shelf(group, items);
                        ctrl.update_focus();
                    }
                    Err(error) => {
                        ctrl.notify(ctrl.trouble(&error));
                        ctrl.update_focus();
                    }
                }
            });

        self.tab_task.replace(Some(task));
    }

    fn load_detail(self: &Rc<Self>, key: TitleKey, kind: MusicKind) {
        if self.says_it_is_offline() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move { app.music_detail(key, kind).await },
            move |result| {
                let Some(ctrl) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(MusicDetail {
                        item,
                        albums,
                        tracks,
                    }) => {
                        ctrl.notify(if albums.is_empty() && tracks.is_empty() {
                            notice::empty(
                                "There is no music in here yet",
                                "Add songs on your media server to see them here.",
                                "",
                                NoticeAct::None,
                            )
                        } else {
                            Notice::default()
                        });
                        ctrl.header.replace(Some(item.clone()));
                        ctrl.shelf(HEADER, vec![item]);
                        ctrl.shelf(CARDS, albums);
                        ctrl.shelf(TRACKS, tracks);
                        ctrl.update_focus();
                    }
                    Err(error) => {
                        ctrl.notify(ctrl.trouble(&error));
                        ctrl.update_focus();
                    }
                }
            },
        );

        self.jobs.borrow_mut().push(task);
        self.update_focus();
    }

    fn sync_playing(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let index = self.playback.current_key().and_then(|key| {
                self.shelves.borrow()[TRACKS as usize]
                    .items
                    .iter()
                    .position(|track| track.key == key)
            });

            ui.global::<MusicData>()
                .set_playing_track(index.map_or(-1, |i| i as i32));
        }
    }

    fn notify(&self, notice: Notice) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MusicData>().set_notice(notice);
        }
    }

    fn trouble(&self, error: &MediaError) -> Notice {
        if self.ctx.is_offline() {
            notice::offline()
        } else {
            notice::failure("Music", error)
        }
    }

    fn shelf(&self, group: i32, items: Vec<MusicItem>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let images = &self.ctx.cards.artwork;
        let mut rows: HashMap<String, Vec<usize>> = HashMap::new();

        let artwork = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let key = if group == TRACKS {
                    String::new()
                } else {
                    images.key(&item.key, item.artwork.poster.as_deref(), Kind::Square)
                };

                if !key.is_empty() {
                    rows.entry(key.clone()).or_default().push(index);
                }

                key
            })
            .collect::<Vec<_>>();
        let show_disc = items
            .iter()
            .any(|item| item.disc.is_some_and(|disc| disc > 1));

        let cards = items
            .iter()
            .zip(&artwork)
            .enumerate()
            .map(|(index, (item, key))| {
                let in_album = self.detail == Some(MusicKind::Album);
                let number = (group == TRACKS).then(|| row_number(index, item.track, in_album));
                let mut entry = card(item, number, images.cached(key));

                if group == TRACKS
                    && in_album
                    && show_disc
                    && let Some(disc) = item.disc
                {
                    entry.position = format!("{disc}.{}", item.track.unwrap_or(1)).into();
                }

                entry
            })
            .collect::<Vec<_>>();
        let model = Rc::new(VecModel::from(cards));
        let data = ui.global::<MusicData>();

        self.shelves.borrow_mut()[group as usize] = Shelf {
            items,
            model: model.clone(),
            artwork,
            rows,
        };

        match group {
            HEADER => {
                data.set_header(model.row_data(0).unwrap_or_default());
                self.request_art(group, 0);
            }
            PLAYED => data.set_played(ModelRc::from(model)),
            ADDED => data.set_added(ModelRc::from(model)),
            CARDS => {
                let count = model.row_count().min(self.columns.get().get() * 2);

                data.set_cards(ModelRc::from(model));

                for index in 0..count {
                    self.request_art(group, index);
                }
            }
            TRACKS => {
                data.set_tracks(ModelRc::from(model));
                self.sync_playing();
            }
            _ => {}
        }
    }

    fn request_art(&self, group: i32, index: usize) {
        let shelves = self.shelves.borrow();

        if let Some(key) = shelves
            .get(group as usize)
            .and_then(|shelf| shelf.artwork.get(index))
        {
            self.ctx.cards.artwork.request(key, Kind::Square);
        }
    }

    fn update_focus(&self) {
        let shelves = self.shelves.borrow();
        let tracks = !shelves[TRACKS as usize].items.is_empty();
        let actions = match self.detail {
            None => vec![0, 1, 2, 3],
            Some(MusicKind::Artist) if self.header.borrow().is_some() => vec![0, 2, 3],
            Some(_) if tracks => vec![0, 1, 2, 3, 4, 5],
            Some(_) if self.header.borrow().is_some() => vec![0, 2],
            Some(_) => vec![0],
        };
        let mut rows = vec![Row::new(
            RowId(BUTTONS as u64),
            Flow::Horizontal,
            focus::keyed(actions),
        )];

        for (group, flow) in [
            (PLAYED, Flow::Horizontal),
            (ADDED, Flow::Horizontal),
            (
                CARDS,
                Flow::Grid {
                    columns: self.columns.get(),
                },
            ),
            (
                TRACKS,
                Flow::Grid {
                    columns: NonZeroUsize::new(3).unwrap(),
                },
            ),
        ] {
            if matches!(group, PLAYED | ADDED) && self.playback.tab.get() != MusicTab::Artists {
                continue;
            }

            let count = shelves[group as usize].items.len() * if group == TRACKS { 3 } else { 1 };

            if count > 0 {
                rows.push(Row::new(RowId(group as u64), flow, focus::indexed(count)));
            }
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MusicData>();

            if data.get_visible() {
                rows.push(Row::new(
                    focus::row(MINI),
                    Flow::Horizontal,
                    focus::indexed(if data.get_can_next() { 4 } else { 3 }),
                ));
            }
        }

        let mut focus = self.focus.borrow_mut();

        focus.set_rows(rows);
        if let Some(ui) = self.ctx.ui.upgrade() {
            focus.set_notice(ui.global::<MusicData>().get_notice());
            focus.sync(&ui);
        }
    }

    fn open_entry(&self, group: i32, index: usize) {
        let shelves = self.shelves.borrow();
        let Some(shelf) = shelves.get(group as usize) else {
            return;
        };
        let Some(entry) = shelf.items.get(index) else {
            return;
        };

        match entry.kind {
            MusicKind::Track => {
                self.playback
                    .send(Action::Start(shelf.items.clone(), Some(index), false))
            }
            kind => self.ctx.open(Page::MusicDetail {
                key: entry.key.clone(),
                kind,
            }),
        }
    }

    fn action(&self, action: MusicAction, index: Option<usize>) {
        let shelves = self.shelves.borrow();
        let tracks = &shelves[TRACKS as usize].items;

        match action {
            MusicAction::Back => self.ctx.back_or(Page::Music),
            MusicAction::Mix => {
                if let Some(item) = self.header.borrow().as_ref() {
                    self.playback.send(Action::Mix(item.key.clone()));
                }
            }
            MusicAction::Play | MusicAction::Shuffle => {
                if action == MusicAction::Shuffle
                    && self.detail == Some(MusicKind::Artist)
                    && let Some(artist) = self.header.borrow().as_ref()
                {
                    self.playback
                        .send(Action::ShuffleArtist(artist.key.clone()));
                } else if !tracks.is_empty() {
                    self.playback.send(Action::Start(
                        tracks.clone(),
                        index,
                        action == MusicAction::Shuffle,
                    ));
                }
            }
            MusicAction::PlayNext | MusicAction::Add => {
                let selected = match index {
                    Some(index) => tracks
                        .get(index)
                        .iter()
                        .map(|track| (*track).clone())
                        .collect(),
                    None => tracks.clone(),
                };

                if !selected.is_empty() {
                    self.playback
                        .send(Action::Insert(selected, action == MusicAction::PlayNext));
                }
            }
        }
    }
}

impl Controller for MusicController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        let group = focus.row.0 as i32;
        let index = focus::item_index(focus);

        if group == BUTTONS {
            if self.detail.is_none() {
                ui.global::<MusicData>().invoke_tab_selected(index as i32);
            } else if let Some(action) = [
                MusicAction::Back,
                MusicAction::Play,
                MusicAction::Mix,
                MusicAction::Shuffle,
                MusicAction::PlayNext,
                MusicAction::Add,
            ]
            .get(index)
            {
                self.action(*action, None);
            }

            return true;
        }

        match group {
            TRACKS => match index % 3 {
                0 => self.open_entry(group, index / 3),
                1 => self.action(MusicAction::PlayNext, Some(index / 3)),
                _ => self.action(MusicAction::Add, Some(index / 3)),
            },
            MINI => {
                let data = ui.global::<MusicData>();
                if index == 0 {
                    data.set_expanded(true);
                } else {
                    transport(&data, index - 1);
                }
            }
            _ => self.open_entry(group, index),
        }
        true
    }

    fn artwork(&self, url: &str, image: &Image) {
        let shelves = self.shelves.borrow();

        for (group, shelf) in shelves.iter().enumerate() {
            let Some(indices) = shelf.rows.get(url) else {
                continue;
            };

            for &index in indices {
                if let Some(mut item) = shelf.model.row_data(index) {
                    item.image = image.clone();
                    item.has_image = true;
                    shelf.model.set_row_data(index, item.clone());

                    if group == HEADER as usize
                        && let Some(ui) = self.ctx.ui.upgrade()
                    {
                        ui.global::<MusicData>().set_header(item);
                    }
                }
            }
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<MusicData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MusicData>().set_scroll(saved.scroll);
        }
    }

    fn leave(&self) {
        if let Some(task) = self.tab_task.borrow_mut().take() {
            task.abort();
        }
        for task in self.jobs.borrow_mut().drain(..) {
            task.abort();
        }
    }
}

fn tabs() -> [MusicTab; 4] {
    [
        MusicTab::Artists,
        MusicTab::Albums,
        MusicTab::Playlists,
        MusicTab::Songs,
    ]
}

fn empty(tab: MusicTab) -> Notice {
    let title = match tab {
        MusicTab::Artists => "No artists yet",
        MusicTab::Albums => "No albums yet",
        MusicTab::Playlists => "No playlists yet",
        MusicTab::Songs => "No songs yet",
    };

    notice::note(
        NoticeKind::Setup,
        title,
        "Connect a media server with a music library to listen here.",
        "Open media servers",
        NoticeAct::Servers,
    )
}

fn row_number(index: usize, track: Option<u32>, in_album: bool) -> usize {
    track
        .filter(|_| in_album)
        .map_or(index + 1, |track| track as usize)
}

fn card(item: &MusicItem, number: Option<usize>, image: Image) -> MusicCardData {
    let subtitle = match (item.kind, item.artist.as_deref(), item.year) {
        (MusicKind::Album, Some(artist), Some(year)) => format!("{artist} · {year}"),
        (MusicKind::Album, None, Some(year)) => year.to_string(),
        (_, artist, _) => artist.unwrap_or_default().to_owned(),
    };
    let duration = item.duration.map(Duration::from).map(format_time);

    MusicCardData {
        title: item.title.as_str().into(),
        subtitle: subtitle.into(),
        has_image: image.size().width > 0,
        image,
        position: number
            .map(|number| number.to_string())
            .unwrap_or_default()
            .into(),
        duration: duration.unwrap_or_default().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_album_shows_its_own_track_numbers() {
        assert_eq!(row_number(0, Some(7), true), 7);
        assert_eq!(row_number(4, None, true), 5);
        assert_eq!(row_number(0, Some(7), false), 1);
        assert_eq!(row_number(1, Some(3), false), 2);
    }

    #[test]
    fn now_playing_graph_reaches_transport_sliders_and_queue() {
        let mut nav = player_navigation();

        let mut visit = |steps: &[Direction]| {
            for &step in steps {
                nav.navigate(step);
            }
            focus::item_value(nav.focus().unwrap())
        };

        assert_eq!(visit(&[]), 4);
        assert_eq!(visit(&[Direction::Up]), 2);
        assert_eq!(visit(&[Direction::Up, Direction::Right]), 1);
        assert_eq!(visit(&[Direction::Left]), 0);
        assert_eq!(
            visit(&[
                Direction::Down,
                Direction::Down,
                Direction::Down,
                Direction::Down
            ]),
            8
        );
        assert_eq!(
            visit(&[Direction::Up, Direction::Right, Direction::Right]),
            9
        );
        assert_eq!(visit(&[Direction::Left]), 7);
        assert_eq!(visit(&[Direction::Left]), 6);
    }
}
