use std::{cell::RefCell, rc::Rc};

use akaru_app::{
    ItemAction, MatchCandidate, MatchProvider, MediaAction, MetadataArtworkOption, MetadataEditor,
    MetadataFields, MetadataImageKind, MetadataTarget, ProfileId, TitleKey,
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::Context;
use crate::{
    AppWindow, FieldFocus, MatchRow, MenuIcon, MetadataData, PageKind, TitleData, TitleMenu,
    TitleMenuItem, WatchOrderData, artwork::Kind, navigation::Page,
};

#[path = "quick_actions.rs"]
mod quick;

const OPEN: i32 = 0;
const EDIT: i32 = 1;
const MATCH: i32 = 2;
const REFRESH: i32 = 3;
const RESET: i32 = 4;
const WATCHED: i32 = 5;
const UNWATCHED: i32 = 6;
const ALERT: i32 = 7;
const SEASON_DOWNLOAD: i32 = 8;
const WATCH_ORDER: i32 = 9;
const TITLE_ACTION: i32 = 10;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Picker {
    #[default]
    Match,
    Details,
    Artwork(MetadataImageKind),
}

enum Found {
    Titles(Vec<MatchCandidate>),
    Artwork(Vec<MetadataArtworkOption>),
}

#[derive(Default)]
struct State {
    key: Option<TitleKey>,
    title: String,
    year: Option<u16>,
    server: Option<String>,
    editor: Option<MetadataEditor>,
    providers: Vec<MatchProvider>,
    active_providers: Vec<MatchProvider>,
    picker: Picker,
    images: Vec<MetadataArtworkOption>,
    results: Vec<MatchCandidate>,
    search: u64,
}

pub struct MetadataUi {
    ctx: Rc<Context>,
    state: RefCell<State>,
    quick: RefCell<quick::Actions>,
    rows: Rc<VecModel<MatchRow>>,
    profile: RefCell<Option<Option<ProfileId>>>,
}

impl MetadataUi {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let this = Rc::new(Self {
            ctx: ctx.clone(),
            state: RefCell::default(),
            quick: RefCell::default(),
            rows: Rc::new(VecModel::default()),
            profile: RefCell::new(None),
        });

        this.bind(ui);
        this.bind_saved(ui);
        this.bind_title_saved(ui);
        this.sync();
        this
    }

    fn bind(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<MetadataData>();

        data.set_results(ModelRc::from(self.rows.clone()));

        let weak = Rc::downgrade(self);

        ui.global::<TitleMenu>().on_request(move |id, title, x, y| {
            if let Some(this) = weak.upgrade() {
                if let Some(ui) = this.ctx.ui.upgrade() {
                    crate::motor::menu_opens(&ui);
                }

                this.request(id, title.as_str(), x, y);
            }
        });

        macro_rules! on {
            ($method:ident, |$this:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = Rc::downgrade(self);

                data.$method(move |$($arg),*| {
                    if let Some($this) = weak.upgrade() {
                        $body;
                    }
                });
            }};
        }

        on!(on_pick, |this, key| this.pick(key));
        on!(on_save, |this| this.save());
        on!(on_find_details, |this| this.open_picker(Picker::Details));
        on!(on_find_artwork, |this, landscape| this.open_picker(
            Picker::Artwork(if landscape {
                MetadataImageKind::Backdrop
            } else {
                MetadataImageKind::Poster
            })
        ));
        on!(on_use_image_url, |this| this.use_image_url());
        on!(on_reset, |this| this.reset());
        on!(on_close_editor, |this| this.close_editor());
        on!(on_search, |this| this.search());
        on!(on_choose_provider, |this, index| this
            .choose_provider(index));
        on!(on_apply, |this, index| this.apply(index));
        on!(on_close_match, |this| this.close_match());
        on!(on_release_results, |this| this.rows.set_vec(Vec::new()));
    }

    pub fn sync(&self) {
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);

        if self.profile.borrow().as_ref() == Some(&profile) {
            return;
        }

        *self.profile.borrow_mut() = Some(profile);
        self.reset_quick();
        self.refresh_overrides();
    }

    pub fn open(&self) -> bool {
        self.ctx.ui.upgrade().is_some_and(|ui| {
            let data = ui.global::<MetadataData>();

            ui.global::<TitleMenu>().get_open() || data.get_editor_open() || data.get_match_open()
        })
    }

    pub fn close(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let menu = ui.global::<TitleMenu>();
        let data = ui.global::<MetadataData>();

        if menu.get_open() {
            menu.set_open(false);
            return true;
        }
        if data.get_match_open() {
            self.close_match();
            return true;
        }
        if data.get_editor_open() {
            self.close_editor();
            return true;
        }

        false
    }

    pub fn artwork(&self, url: &str, image: &Image) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MetadataData>();

            if data.get_poster_key() == url {
                data.set_poster_preview(image.clone());
            }
            if data.get_backdrop_key() == url {
                data.set_backdrop_preview(image.clone());
            }
        }

        for index in 0..self.rows.row_count() {
            if let Some(mut row) = self.rows.row_data(index)
                && row.poster_url == url
            {
                row.poster = image.clone();
                self.rows.set_row_data(index, row);
            }
        }
    }

    fn refresh_overrides(&self) {
        self.ctx
            .cards
            .set_overrides(self.ctx.app.title_overrides().unwrap_or_default());
    }

    fn request(&self, id: i32, fallback: &str, x: f32, y: f32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some(key) = self.ctx.cards.key(id) else {
            return;
        };
        let menu = self.ctx.app.metadata_menu(&key);
        let title = if menu.title.is_empty() {
            fallback.to_owned()
        } else {
            menu.title.clone()
        };

        let overridden = menu.overridden || self.ctx.cards.has_override(&key);
        let watch = self.ctx.app.actions(&key).ok().and_then(|actions| {
            actions.into_iter().find_map(
                |ItemAction {
                     action,
                     availability,
                 }| {
                    match action {
                        MediaAction::MarkWatched { .. } => Some(WATCHED),
                        MediaAction::MarkUnwatched { .. } => Some(UNWATCHED),
                        _ => None,
                    }
                    .filter(|_| availability.is_ok())
                },
            )
        });
        let parent = self.ctx.app.server_episode_has_parent(&key);
        let mut items = Vec::new();
        let data = ui.global::<TitleData>();
        let on_title = ui.get_page() == PageKind::Title && data.get_header().id == id;

        if on_title {
            for action in data
                .get_actions()
                .iter()
                .filter(|action| action.enabled && !matches!(action.key, 3 | 4))
            {
                items.push(item(
                    TITLE_ACTION + action.key,
                    action.label.as_str(),
                    super::title::action_icon(action.key),
                    false,
                ));
            }
            if data.get_has_episodes() && data.get_header().playable {
                items.push(item(
                    SEASON_DOWNLOAD,
                    "Download season",
                    MenuIcon::Download,
                    false,
                ));
            }
            if ui.global::<WatchOrderData>().get_enabled() {
                items.push(item(WATCH_ORDER, "Watch order", MenuIcon::Order, false));
            }
            if data.get_can_alert() {
                items.push(item(
                    ALERT,
                    if data.get_alert_on() {
                        "Change availability alert"
                    } else {
                        "Alert me when available"
                    },
                    MenuIcon::Alert,
                    false,
                ));
            }
        } else if parent != Some(false) {
            items.push(item(
                OPEN,
                if parent == Some(true) {
                    "Open show"
                } else {
                    "Open"
                },
                MenuIcon::Open,
                false,
            ));
        }
        items.extend([
            item(EDIT, "Edit details…", MenuIcon::Edit, !items.is_empty()),
            item(
                MATCH,
                if menu.server.is_some() {
                    "Fix match…"
                } else {
                    "Choose where details come from…"
                },
                MenuIcon::Search,
                false,
            ),
        ]);

        if menu.server.is_some() {
            items.push(item(REFRESH, "Refresh details", MenuIcon::Refresh, false));
        }
        if overridden {
            items.push(item(
                RESET,
                "Restore original details",
                MenuIcon::Restore,
                false,
            ));
        }
        if !on_title && let Some(watch) = watch {
            items.push(item(
                watch,
                if watch == WATCHED {
                    "Mark as watched"
                } else {
                    "Mark as unwatched"
                },
                MenuIcon::Done,
                true,
            ));
        }

        let detail = match (&menu.server, overridden) {
            (Some(server), _) => format!("Plex · {server}"),
            (None, true) => "Edited on this device".to_owned(),
            (None, false) => String::new(),
        };
        let data = ui.global::<MetadataData>();
        let popup = ui.global::<TitleMenu>();

        data.set_menu_title(title.as_str().into());
        data.set_menu_detail(detail.into());
        data.set_menu_items(ModelRc::new(VecModel::from(items)));
        popup.set_x(x);
        popup.set_y(y);
        popup.set_open(true);

        *self.state.borrow_mut() = State {
            key: Some(key),
            title,
            year: menu.year,
            server: menu.server,
            providers: menu.providers,
            ..State::default()
        };
    }

    fn key(&self) -> Option<TitleKey> {
        self.state.borrow().key.clone()
    }

    fn pick(self: &Rc<Self>, choice: i32) {
        if self.pick_quick(choice) {
            return;
        }

        let Some(key) = self.key() else {
            return;
        };

        if choice >= ALERT
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            let data = ui.global::<TitleData>();

            if ui.get_page() != PageKind::Title
                || self.ctx.cards.key(data.get_header().id).as_ref() != Some(&key)
            {
                return;
            }
            match choice {
                ALERT => data.invoke_edit_alert(),
                SEASON_DOWNLOAD => data.invoke_download_season(),
                WATCH_ORDER => ui.global::<WatchOrderData>().invoke_launch(),
                key => data.invoke_act(key - TITLE_ACTION),
            }
            return;
        }
        match choice {
            OPEN => self.ctx.open(Page::title(key)),
            EDIT => self.edit(key),
            MATCH => self.open_picker(Picker::Match),
            REFRESH => self.refresh(key),
            RESET => self.restore(key, false),
            WATCHED | UNWATCHED => self.mark(key, choice == WATCHED),
            _ => {}
        }
    }

    fn edit(self: &Rc<Self>, key: TitleKey) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();

        fill(&data, &MetadataFields::default());
        data.set_poster_key(SharedString::new());
        data.set_backdrop_key(SharedString::new());
        data.set_poster_preview(Image::default());
        data.set_backdrop_preview(Image::default());
        data.set_editor_heading("Edit details".into());
        data.set_editor_note(self.state.borrow().title.as_str().into());
        data.set_editor_resettable(false);
        data.set_busy(true);
        data.set_status("Loading details…".into());
        data.set_editor_open(true);

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.metadata_editor(key).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<MetadataData>();

                if !data.get_editor_open() {
                    return;
                }
                data.set_busy(false);

                match result {
                    Ok(editor) if this.key().as_ref() == Some(&editor.key) => {
                        fill(&data, &editor.fields);
                        this.preview(
                            &data,
                            &editor.key,
                            MetadataImageKind::Poster,
                            &editor.fields.poster,
                        );
                        this.preview(
                            &data,
                            &editor.key,
                            MetadataImageKind::Backdrop,
                            &editor.fields.backdrop,
                        );
                        data.set_editor_note(editor_note(&editor).into());
                        data.set_editor_resettable(
                            editor.overridden && editor.target == MetadataTarget::Local,
                        );
                        data.set_status("".into());
                        this.state.borrow_mut().editor = Some(editor);
                    }
                    Ok(_) => {}
                    Err(error) => data.set_status(crate::text::explain(&error).into()),
                }
            },
        );
    }

    fn save(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();
        let Some(editor) = self.state.borrow().editor.clone() else {
            return;
        };
        let year = data.get_year();
        let year = year.trim();
        let year = if year.is_empty() {
            None
        } else {
            match year.parse::<u16>() {
                Ok(year) if (1870..=2200).contains(&year) => Some(year),
                _ => {
                    data.set_status("Enter the year as four digits.".into());
                    return;
                }
            }
        };

        let fields = MetadataFields {
            title: data.get_title().trim().to_owned(),
            sort_title: data.get_sort_title().trim().to_owned(),
            original_title: data.get_original_title().trim().to_owned(),
            year,
            overview: data.get_summary().trim().to_owned(),
            studio: data.get_studio().trim().to_owned(),
            genres: split_genres(&data.get_genres()),
            content_rating: data.get_rating().trim().to_owned(),
            poster: data.get_poster().trim().to_owned(),
            backdrop: data.get_backdrop().trim().to_owned(),
        };

        let allowed = |new: &str, before: &str| {
            new.is_empty()
                || new == before
                || web_image_url(new)
                || matches!(editor.target, MetadataTarget::Server { .. })
                    && ["metadata://", "media://", "upload://", "/library/metadata/"]
                        .iter()
                        .any(|prefix| new.starts_with(prefix))
        };

        if !allowed(&fields.poster, &editor.fields.poster)
            || !allowed(&fields.backdrop, &editor.fields.backdrop)
        {
            data.set_status("Choose an image or paste a full image address.".into());
            return;
        }

        data.set_busy(true);
        data.set_status("".into());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let server = matches!(editor.target, MetadataTarget::Server { .. });

        self.ctx.spawn(
            async move { app.save_metadata(&editor, fields).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                this.finish(
                    result.map(|()| {
                        if server {
                            "Details saved to Plex"
                        } else {
                            "Details saved"
                        }
                        .to_owned()
                    }),
                    Dialog::Editor,
                );
            },
        );
    }

    fn reset(self: &Rc<Self>) {
        if let Some(key) = self.key() {
            self.restore(key, true);
        }
    }

    fn restore(self: &Rc<Self>, key: TitleKey, from_editor: bool) {
        if from_editor && let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MetadataData>().set_busy(true);
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.reset_metadata(key).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                this.finish(
                    result.map(|()| "Original details restored".to_owned()),
                    if from_editor {
                        Dialog::Editor
                    } else {
                        Dialog::None
                    },
                );
            },
        );
    }

    fn refresh(&self, key: TitleKey) {
        let app = self.ctx.app.clone();
        let ctx = self.ctx.clone();
        let server = self.state.borrow().server.clone().unwrap_or_default();

        self.ctx.spawn(
            async move { app.refresh_metadata(key).await },
            move |result| match result {
                Ok(()) => ctx.toast(&format!("{server} is refreshing this title")),
                Err(error) => ctx.toast(&crate::text::explain(&error)),
            },
        );
    }

    fn mark(&self, key: TitleKey, watched: bool) {
        let app = self.ctx.app.clone();
        let ctx = self.ctx.clone();
        let action = if watched {
            MediaAction::MarkWatched { key }
        } else {
            MediaAction::MarkUnwatched { key }
        };

        self.ctx.spawn(
            async move { app.perform(action).await },
            move |result| match result {
                Ok(_) => ctx.toast(if watched {
                    "Marked as watched"
                } else {
                    "Marked as unwatched"
                }),
                Err(error) => ctx.toast(&crate::text::explain(&error)),
            },
        );
    }

    fn open_picker(self: &Rc<Self>, picker: Picker) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();
        let mut state = self.state.borrow_mut();

        if picker != Picker::Match && state.editor.is_none() {
            return;
        }

        let providers = state
            .providers
            .iter()
            .copied()
            .filter(|provider| picker != Picker::Details || *provider != MatchProvider::Server)
            .collect::<Vec<_>>();
        let artwork = matches!(picker, Picker::Artwork(_));
        let preferred = providers
            .iter()
            .position(|provider| {
                matches!(
                    (provider, &state.key),
                    (MatchProvider::Server, _)
                        | (MatchProvider::AniList, Some(TitleKey::AniList(_)))
                )
            })
            .or_else(|| {
                providers.iter().position(|provider| {
                    matches!(
                        provider,
                        MatchProvider::Lookup(akaru_app::LookupProvider::TvMaze)
                    )
                })
            })
            .unwrap_or(0);
        let names = providers
            .iter()
            .map(|provider| SharedString::from(provider.name()))
            .collect::<Vec<_>>();
        let heading = match picker {
            Picker::Match if state.server.is_some() => "Fix match",
            Picker::Match => "Choose where details come from",
            Picker::Details => "Find title details",
            Picker::Artwork(MetadataImageKind::Poster) => "Choose a poster",
            Picker::Artwork(MetadataImageKind::Backdrop) => "Choose a backdrop",
        };
        let note = match picker {
            Picker::Match => match_note(&state.title, state.server.as_deref()),
            Picker::Details => "Choose the right title to fill in the details. Your artwork stays the same.".into(),
            Picker::Artwork(_) => "Pick an image from Plex when available, or search another source. Nothing changes until you save.".into(),
        };

        state.active_providers = providers;
        state.picker = picker;
        data.set_match_heading(heading.into());
        data.set_match_note(note.into());
        data.set_providers(ModelRc::from(names.as_slice()));
        data.set_provider(i32::try_from(preferred).unwrap_or(0));
        if picker == Picker::Match {
            data.set_query(state.title.as_str().into());
            data.set_query_year(
                state
                    .year
                    .map(|year| year.to_string())
                    .unwrap_or_default()
                    .into(),
            );
        } else {
            data.set_query(data.get_title());
            data.set_query_year(data.get_year());
        }
        data.set_artwork_mode(artwork);
        data.set_landscape(picker == Picker::Artwork(MetadataImageKind::Backdrop));
        data.set_title_search(
            !artwork || state.active_providers.get(preferred) != Some(&MatchProvider::Server),
        );
        data.set_image_url(SharedString::new());
        data.set_match_status(SharedString::new());
        data.set_busy(false);
        data.set_match_open(true);
        drop(state);
        self.rows.set_vec(Vec::new());
        self.search();
    }

    fn preview_url(&self, key: &TitleKey, kind: MetadataImageKind, url: &str) -> String {
        if web_image_url(url) {
            url.to_owned()
        } else if url.starts_with("/library/metadata/") || url.starts_with("/Items/") {
            self.ctx.cards.artwork.key(key, Some(url), art_kind(kind))
        } else {
            String::new()
        }
    }

    fn preview(&self, data: &MetadataData<'_>, key: &TitleKey, kind: MetadataImageKind, url: &str) {
        let source = self.preview_url(key, kind, url);
        let image = self.ctx.cards.artwork.image(&source, art_kind(kind));
        match kind {
            MetadataImageKind::Poster => {
                data.set_poster_key(source.into());
                data.set_poster_preview(image);
            }
            MetadataImageKind::Backdrop => {
                data.set_backdrop_key(source.into());
                data.set_backdrop_preview(image);
            }
        }
    }

    fn use_image_url(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();
        let url = data.get_image_url().trim().to_owned();

        if !web_image_url(&url) {
            data.set_match_status("Paste a full image address that starts with https://.".into());
            return;
        }
        if let Picker::Artwork(kind) = self.state.borrow().picker {
            self.choose_artwork(&data, kind, &url, &url);
        }
        self.close_match();
    }

    fn choose_artwork(
        &self,
        data: &MetadataData<'_>,
        kind: MetadataImageKind,
        value: &str,
        thumbnail: &str,
    ) {
        let Some(key) = self.key() else { return };

        self.preview(data, &key, kind, thumbnail);
        match kind {
            MetadataImageKind::Poster => data.set_poster(value.into()),
            MetadataImageKind::Backdrop => data.set_backdrop(value.into()),
        }
    }

    fn choose_provider(self: &Rc<Self>, index: i32) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MetadataData>().set_provider(index);
        }

        self.search();
    }

    fn search(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();
        let (key, provider, generation, picker) = {
            let mut state = self.state.borrow_mut();

            state.search += 1;
            state.results.clear();
            state.images.clear();

            let Some(provider) = usize::try_from(data.get_provider())
                .ok()
                .and_then(|index| state.active_providers.get(index).copied())
            else {
                return;
            };
            let Some(key) = state.key.clone() else {
                return;
            };

            (key, provider, state.search, state.picker)
        };
        let query = data.get_query().trim().to_owned();
        let year = data.get_query_year().trim().parse::<u16>().ok();

        self.rows.set_vec(Vec::new());

        let server_artwork =
            matches!(picker, Picker::Artwork(_)) && provider == MatchProvider::Server;

        data.set_title_search(!server_artwork);
        if query.is_empty() && !server_artwork {
            data.set_searching(false);
            data.set_match_status("Type a title to search.".into());
            return;
        }
        if self.ctx.is_offline() {
            data.set_searching(false);
            data.set_match_status("Online sources can’t be searched in offline mode.".into());
            return;
        }
        data.set_searching(true);
        data.set_match_status(format!("Searching {}…", provider.name()).into());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            {
                let key = key.clone();
                async move {
                    match picker {
                        Picker::Artwork(kind) => app.search_metadata_artwork(&key, provider, query, year, kind).await.map(Found::Artwork),
                        _ => app.search_metadata(&key, provider, query, year).await.map(Found::Titles),
                    }
                }
            },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                if this.state.borrow().search != generation {
                    return;
                }

                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<MetadataData>();

                data.set_searching(false);

                match result {
                    Ok(Found::Titles(found)) => {
                        let rows: Vec<MatchRow> =
                            found.iter().map(|found| this.row(found)).collect();

                        data.set_match_status(
                            if found.is_empty() {
                                format!("{} has no matches for this search.", provider.name())
                            } else {
                                String::new()
                            }
                            .into(),
                        );
                        this.rows.set_vec(rows);
                        this.state.borrow_mut().results = found;
                    }
                    Ok(Found::Artwork(images)) => {
                        let Picker::Artwork(kind) = picker else {
                            return;
                        };
                        let current = match kind {
                            MetadataImageKind::Poster => data.get_poster(),
                            MetadataImageKind::Backdrop => data.get_backdrop(),
                        };

                        let rows = images.iter().map(|image| {
                            let url = this.preview_url(&key, kind, &image.thumbnail);
                            MatchRow {
                                title: image.label.as_str().into(),
                                detail: image.detail.as_str().into(),
                                poster: this.ctx.cards.artwork.image(&url, art_kind(kind)),
                                poster_url: url.into(),
                                current: current == image.value.as_str() || image.selected && current.as_str() == image.thumbnail,
                                ..Default::default()
                            }
                        }).collect::<Vec<_>>();

                        data.set_match_status(if rows.is_empty() {
                            "No matching images from this source. Try another source or another title."
                        } else { "" }.into());
                        this.rows.set_vec(rows);
                        this.state.borrow_mut().images = images;
                    }
                    Err(error) => data.set_match_status(crate::text::explain(&error).into()),
                }
            },
        );
    }

    fn row(&self, found: &MatchCandidate) -> MatchRow {
        let poster_url = found.poster.clone().unwrap_or_default();

        MatchRow {
            title: found.title.as_str().into(),
            detail: match_detail(found).into(),
            overview: found.overview.as_str().into(),
            poster: self.ctx.cards.artwork.image(&poster_url, Kind::Cover),
            poster_url: poster_url.into(),
            current: found.current,
        }
    }

    fn apply(self: &Rc<Self>, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();
        let picker = self.state.borrow().picker;

        if let Picker::Artwork(kind) = picker {
            let choice = usize::try_from(index)
                .ok()
                .and_then(|index| self.state.borrow().images.get(index).cloned());

            if let Some(choice) = choice {
                self.choose_artwork(&data, kind, &choice.value, &choice.thumbnail);
                self.close_match();
            }
            return;
        }

        let (key, candidate) = {
            let state = self.state.borrow();
            let Some(candidate) = usize::try_from(index)
                .ok()
                .and_then(|index| state.results.get(index).cloned())
            else {
                return;
            };
            let Some(key) = state.key.clone() else {
                return;
            };

            (key, candidate)
        };

        if picker == Picker::Details {
            data.set_title(candidate.title.as_str().into());
            if let Some(title) = candidate.original_title {
                data.set_original_title(title.into());
            }
            if let Some(year) = candidate.year {
                data.set_year(year.to_string().into());
            }
            if !candidate.overview.is_empty() {
                data.set_summary(candidate.overview.into());
            }
            if !candidate.genres.is_empty() {
                data.set_genres(candidate.genres.join(", ").into());
            }
            if let Some(studio) = candidate.studio {
                data.set_studio(studio.into());
            }
            if let Some(rating) = candidate.content_rating {
                data.set_rating(rating.into());
            }
            self.close_match();
            return;
        }

        let name = candidate.title.clone();
        let provider = candidate.provider;

        data.set_busy(true);
        data.set_match_status(format!("Using {name}…").into());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.apply_metadata_match(key, candidate).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                this.finish(
                    result.map(|()| match provider {
                        MatchProvider::Server => format!("Plex matched this title to {name}"),
                        provider => format!("Using {} details for {name}", provider.name()),
                    }),
                    Dialog::Match,
                );
            },
        );
    }

    fn finish(&self, result: Result<String, akaru_app::MetadataEditError>, dialog: Dialog) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MetadataData>();

        data.set_busy(false);

        match result {
            Ok(message) => {
                self.refresh_overrides();

                match dialog {
                    Dialog::Editor => self.close_editor(),
                    Dialog::Match => self.close_match(),
                    Dialog::None => {}
                }

                self.ctx.toast(&message);
                self.ctx.reload();
            }
            Err(error) => {
                let message = crate::text::explain(&error);

                match dialog {
                    Dialog::Editor => data.set_status(message.into()),
                    Dialog::Match => data.set_match_status(message.into()),
                    Dialog::None => self.ctx.toast(&message),
                }
            }
        }
    }

    fn close_editor(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MetadataData>();

            data.set_editor_open(false);
            reclaim(&ui);
        }

        self.state.borrow_mut().editor = None;
    }

    fn close_match(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MetadataData>();

            data.set_match_open(false);
            data.set_busy(false);
            reclaim(&ui);
        }

        let mut state = self.state.borrow_mut();

        state.search += 1;
        state.results.clear();
        state.images.clear();
        state.picker = Picker::Match;
    }
}

fn art_kind(kind: MetadataImageKind) -> Kind {
    match kind {
        MetadataImageKind::Poster => Kind::Cover,
        MetadataImageKind::Backdrop => Kind::Banner,
    }
}

fn web_image_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|parsed| {
        matches!(parsed.scheme(), "http" | "https")
            && parsed.host_str().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none()
    })
}

#[derive(Clone, Copy)]
enum Dialog {
    Editor,
    Match,
    None,
}

fn item(key: i32, label: &str, icon: MenuIcon, divider: bool) -> TitleMenuItem {
    TitleMenuItem {
        key,
        label: label.into(),
        icon,
        divider,
    }
}

fn reclaim(ui: &AppWindow) {
    if ui.global::<FieldFocus>().get_editing() {
        ui.invoke_reclaim_keys();
    }
}

fn fill(data: &MetadataData<'_>, fields: &MetadataFields) {
    data.set_title(fields.title.as_str().into());
    data.set_sort_title(fields.sort_title.as_str().into());
    data.set_original_title(fields.original_title.as_str().into());
    data.set_year(
        fields
            .year
            .map(|year| year.to_string())
            .unwrap_or_default()
            .into(),
    );
    data.set_summary(fields.overview.as_str().into());
    data.set_studio(fields.studio.as_str().into());
    data.set_genres(fields.genres.join(", ").into());
    data.set_rating(fields.content_rating.as_str().into());
    data.set_poster(fields.poster.as_str().into());
    data.set_backdrop(fields.backdrop.as_str().into());
}

fn editor_note(editor: &MetadataEditor) -> String {
    match &editor.target {
        MetadataTarget::Server { name } => format!(
            "Changes are saved to {name}. Plex keeps the fields you edit when it refreshes."
        ),
        MetadataTarget::Local => {
            "Changes are kept on this device for this profile and change only what Akaru shows."
                .to_owned()
        }
    }
}

fn match_note(title: &str, server: Option<&str>) -> String {
    let title = if title.is_empty() {
        "this title"
    } else {
        title
    };

    match server {
        Some(server) => format!(
            "Pick the right entry for {title}. A Plex result changes it on {server}. Other sources change only what Akaru shows."
        ),
        None => format!(
            "Pick where the details of {title} come from. This changes only what Akaru shows."
        ),
    }
}

fn match_detail(found: &MatchCandidate) -> String {
    let mut parts = Vec::new();

    if let Some(year) = found.year {
        parts.push(year.to_string());
    }
    if let Some(format) = &found.format {
        parts.push(format.clone());
    }
    if let Some(studio) = &found.studio {
        parts.push(studio.clone());
    }
    if let Some(original) = &found.original_title {
        parts.push(original.clone());
    }
    if let Some(score) = found.score {
        parts.push(format!("Score {score}"));
    }
    if !found.genres.is_empty() {
        parts.push(
            found
                .genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        );
    }

    parts.join(" · ")
}

pub fn split_genres(text: &str) -> Vec<String> {
    let mut genres: Vec<String> = Vec::new();

    for genre in text.split([',', ';']).map(str::trim) {
        if !genre.is_empty() && !genres.iter().any(|seen| seen.eq_ignore_ascii_case(genre)) {
            genres.push(genre.to_owned());
        }
    }

    genres
}

#[cfg(test)]
mod tests {
    use super::split_genres;

    #[test]
    fn genres_split_on_commas_and_drop_repeats() {
        assert_eq!(
            split_genres(" Action, Drama;; action ,Sci-Fi "),
            ["Action", "Drama", "Sci-Fi"]
        );
        assert!(split_genres("  ,  ").is_empty());
    }
}
